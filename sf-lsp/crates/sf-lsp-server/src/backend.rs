use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ropey::Rope;
use sf_lsp_analysis::completion::{complete, hover, signature_help};
use sf_lsp_analysis::diagnostics::semantic_diagnostics;
use sf_lsp_analysis::navigation::{document_symbols, find_references, goto_definition, workspace_symbols};
use sf_lsp_analysis::syntax_to_lsp_diagnostics;
use sf_lsp_index::WorkspaceIndex;
use sf_lsp_parser::{IncrementalParser, SourceKind, extract_syntax_errors};
use tower_lsp::jsonrpc::Result as LspResult;
use tower_lsp::lsp_types::{
    CompletionOptions, CompletionParams, CompletionResponse, Diagnostic, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DidSaveTextDocumentParams, DocumentSymbolParams,
    DocumentSymbolResponse, GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverParams,
    HoverProviderCapability, InitializeParams, InitializeResult, InitializedParams, Location, MessageType,
    OneOf, ReferenceParams, ServerCapabilities, ServerInfo, SignatureHelp, SignatureHelpOptions,
    SignatureHelpParams, SymbolInformation, TextDocumentSyncCapability, TextDocumentSyncKind, Url,
    WorkspaceSymbolParams,
};
use tower_lsp::{Client, LanguageServer};
use tracing::{error, info, warn};
use tree_sitter::Tree;

use crate::vfs::{DocumentStore, OpenDocument, apply_content_changes};

const DEBOUNCE_DELAY: Duration = Duration::from_millis(120);

pub struct Backend {
    client: Client,
    index: Arc<WorkspaceIndex>,
    docs: Arc<DocumentStore>,
    workspace_root: OnceLock<PathBuf>,
}

impl Backend {
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self {
            client,
            index: Arc::new(WorkspaceIndex::new()),
            docs: Arc::new(DocumentStore::new()),
            workspace_root: OnceLock::new(),
        }
    }

    async fn parse_and_publish(&self, uri: Url) {
        let Ok(path) = uri.to_file_path() else {
            return;
        };
        let snapshot = {
            let Some(doc) = self.docs.docs.get(&uri) else {
                return;
            };
            (doc.kind, doc.rope.clone(), doc.tree.clone(), doc.version)
        };
        let (kind, rope, old_tree, version) = snapshot;

        if kind.tree_sitter_language().is_none() {
            return;
        }

        let index = Arc::clone(&self.index);
        let path_for_task = path.clone();
        let parse_res = tokio::task::spawn_blocking(move || {
            let mut parser = IncrementalParser::new(kind)?;
            let tree = parser.parse_rope(&rope, old_tree.as_ref())?;
            let syntax_errors = extract_syntax_errors(&tree, &rope);
            let mut diagnostics = syntax_to_lsp_diagnostics(&syntax_errors);
            let text = rope.to_string();
            let fp_changed = index.reindex_source(&path_for_task, kind, &text);
            diagnostics.extend(semantic_diagnostics(&path_for_task, kind, &index));
            Ok::<(Tree, Vec<Diagnostic>, bool), sf_lsp_parser::ParserError>((tree, diagnostics, fp_changed))
        })
        .await;

        match parse_res {
            Ok(Ok((new_tree, diagnostics, fp_changed))) => {
                if let Some(mut doc) = self.docs.docs.get_mut(&uri)
                    && doc.version == version
                {
                    doc.tree = Some(new_tree);
                }
                self.client
                    .publish_diagnostics(uri, diagnostics, Some(version))
                    .await;
                if fp_changed {
                    revalidate_dependents(&self.index, &self.docs, &self.client, &path, kind).await;
                }
            }
            Ok(Err(err)) => {
                warn!(%uri, %err, "parse error while computing diagnostics");
            }
            Err(join_err) => {
                error!(%uri, %join_err, "blocking parse task panicked");
            }
        }
    }

    fn schedule_debounced_parse(&self, uri: Url) {
        let Ok(path) = uri.to_file_path() else {
            return;
        };
        let token = self.docs.reset_debounce(&uri);
        let client = self.client.clone();
        let docs = Arc::clone(&self.docs);
        let index = Arc::clone(&self.index);

        tokio::spawn(async move {
            tokio::select! {
                () = token.cancelled() => {}
                () = tokio::time::sleep(DEBOUNCE_DELAY) => {
                    let Some((kind, rope, old_tree, version)) = docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone(), d.tree.clone(), d.version)) else {
                        return;
                    };
                    if kind.tree_sitter_language().is_none() {
                        return;
                    }
                    let path_for_task = path.clone();
                    let index_for_task = Arc::clone(&index);
                    let parse_res = tokio::task::spawn_blocking(move || {
                        let mut parser = IncrementalParser::new(kind)?;
                        let tree = parser.parse_rope(&rope, old_tree.as_ref())?;
                        let syntax_errors = extract_syntax_errors(&tree, &rope);
                        let mut diagnostics = syntax_to_lsp_diagnostics(&syntax_errors);
                        let text = rope.to_string();
                        let fp_changed = index_for_task.reindex_source(&path_for_task, kind, &text);
                        diagnostics.extend(semantic_diagnostics(&path_for_task, kind, &index_for_task));
                        Ok::<(Tree, Vec<Diagnostic>, bool), sf_lsp_parser::ParserError>((
                            tree,
                            diagnostics,
                            fp_changed,
                        ))
                    }).await;

                    if token.is_cancelled() {
                        return;
                    }
                    if let Ok(Ok((new_tree, diagnostics, fp_changed))) = parse_res {
                        if let Some(mut doc) = docs.docs.get_mut(&uri)
                            && doc.version == version
                        {
                            doc.tree = Some(new_tree);
                        }
                        client.publish_diagnostics(uri, diagnostics, Some(version)).await;
                        if fp_changed {
                            revalidate_dependents(&index, &docs, &client, &path, kind).await;
                        }
                    }
                }
            }
        });
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> LspResult<InitializeResult> {
        let root_path = params
            .root_uri
            .as_ref()
            .and_then(|u| u.to_file_path().ok())
            .or_else(|| {
                params
                    .workspace_folders
                    .as_ref()
                    .and_then(|folders| folders.first())
                    .and_then(|f| f.uri.to_file_path().ok())
            });

        if let Some(root) = root_path {
            let _ = self.workspace_root.set(root);
        }

        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "sf-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::INCREMENTAL,
                )),
                document_symbol_provider: Some(OneOf::Left(true)),
                workspace_symbol_provider: Some(OneOf::Left(true)),
                definition_provider: Some(OneOf::Left(true)),
                references_provider: Some(OneOf::Left(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![
                        ".".to_string(),
                        "<".to_string(),
                        "{".to_string(),
                        "/".to_string(),
                        ":".to_string(),
                    ]),
                    ..CompletionOptions::default()
                }),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
                    ..SignatureHelpOptions::default()
                }),
                ..ServerCapabilities::default()
            },
        })
    }

    async fn initialized(&self, _params: InitializedParams) {
        if let Some(root) = self.workspace_root.get().cloned() {
            let index = Arc::clone(&self.index);
            let docs = Arc::clone(&self.docs);
            let client = self.client.clone();
            tokio::spawn(async move {
                let idx_clone = Arc::clone(&index);
                let res = tokio::task::spawn_blocking(move || idx_clone.discover_and_index(&root)).await;
                match res {
                    Ok(Ok(stats)) => {
                        info!(?stats, "SFDX workspace indexed");
                        client
                            .log_message(
                                MessageType::INFO,
                                format!(
                                    "sf-lsp indexed {} files ({} Apex, {} LWC bundles, {} SObjects) in {}ms",
                                    stats.files_indexed,
                                    stats.apex_files,
                                    stats.lwc_bundles,
                                    stats.sobjects,
                                    stats.elapsed_ms
                                ),
                            )
                            .await;
                        revalidate_all_open(&index, &docs, &client).await;
                    }
                    Ok(Err(err)) => {
                        warn!(%err, "workspace indexing failed");
                        client
                            .log_message(MessageType::WARNING, format!("sf-lsp index error: {err}"))
                            .await;
                    }
                    Err(err) => {
                        error!(%err, "workspace indexing task panicked");
                    }
                }
            });
        }
    }

    async fn shutdown(&self) -> LspResult<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri;
        let Ok(path) = uri.to_file_path() else {
            return;
        };
        let Some(kind) = SourceKind::from_path(&path) else {
            return;
        };

        self.index.intern_file(path);
        self.docs.docs.insert(
            uri.clone(),
            OpenDocument {
                kind,
                rope: Rope::from_str(&params.text_document.text),
                tree: None,
                version: params.text_document.version,
            },
        );
        self.parse_and_publish(uri).await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        if let Some(mut doc) = self.docs.docs.get_mut(&uri) {
            doc.version = params.text_document.version;
            if let Err(err) = apply_content_changes(&mut doc, params.content_changes) {
                warn!(%uri, %err, "failed to apply incremental change");
                return;
            }
        } else {
            return;
        }
        self.schedule_debounced_parse(uri);
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri;
        self.docs.cancel_debounce(&uri);
        self.parse_and_publish(uri).await;
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.docs.cancel_debounce(&uri);
        self.docs.docs.remove(&uri);
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> LspResult<Option<DocumentSymbolResponse>> {
        let uri = params.text_document.uri;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some(kind) = SourceKind::from_path(&path) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let syms = tokio::task::spawn_blocking(move || document_symbols(&path, kind, &index))
            .await
            .unwrap_or_default();
        Ok(Some(DocumentSymbolResponse::Nested(syms)))
    }

    async fn symbol(&self, params: WorkspaceSymbolParams) -> LspResult<Option<Vec<SymbolInformation>>> {
        let query = params.query;
        let index = Arc::clone(&self.index);
        let syms = tokio::task::spawn_blocking(move || workspace_symbols(&query, &index))
            .await
            .unwrap_or_default();
        Ok(Some(syms))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> LspResult<Option<GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some((kind, rope)) = self.docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone())) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let loc = tokio::task::spawn_blocking(move || goto_definition(&path, pos, kind, &rope, &index))
            .await
            .ok()
            .flatten();
        Ok(loc.map(GotoDefinitionResponse::Scalar))
    }

    async fn references(&self, params: ReferenceParams) -> LspResult<Option<Vec<Location>>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some((kind, rope)) = self.docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone())) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let locs = tokio::task::spawn_blocking(move || find_references(&path, pos, kind, &rope, &index))
            .await
            .unwrap_or_default();
        Ok(Some(locs))
    }

    async fn completion(&self, params: CompletionParams) -> LspResult<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some((kind, rope)) = self.docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone())) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let items = tokio::task::spawn_blocking(move || complete(&path, pos, kind, &rope, &index))
            .await
            .unwrap_or_default();
        Ok(Some(CompletionResponse::Array(items)))
    }

    async fn hover(&self, params: HoverParams) -> LspResult<Option<Hover>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some((kind, rope)) = self.docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone())) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let result = tokio::task::spawn_blocking(move || hover(&path, pos, kind, &rope, &index))
            .await
            .ok()
            .flatten();
        Ok(result)
    }

    async fn signature_help(&self, params: SignatureHelpParams) -> LspResult<Option<SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let Some((kind, rope)) = self.docs.docs.get(&uri).map(|d| (d.kind, d.rope.clone())) else {
            return Ok(None);
        };
        let index = Arc::clone(&self.index);
        let result = tokio::task::spawn_blocking(move || signature_help(&path, pos, kind, &rope, &index))
            .await
            .ok()
            .flatten();
        Ok(result)
    }
}

async fn revalidate_dependents(
    index: &Arc<WorkspaceIndex>,
    docs: &Arc<DocumentStore>,
    client: &Client,
    changed_path: &std::path::Path,
    kind: SourceKind,
) {
    let dep_ids = index.dependent_files_for_source(changed_path, kind);
    for dep_id in dep_ids {
        let Some(dep_path) = index.paths_by_id.get(&dep_id).map(|p| p.clone()) else {
            continue;
        };
        let Ok(dep_uri) = Url::from_file_path(&dep_path) else {
            continue;
        };
        revalidate_open_uri(index, docs, client, dep_uri, dep_path).await;
    }
}

async fn revalidate_all_open(index: &Arc<WorkspaceIndex>, docs: &Arc<DocumentStore>, client: &Client) {
    let open_uris: Vec<Url> = docs.docs.iter().map(|entry| entry.key().clone()).collect();
    for uri in open_uris {
        if let Ok(path) = uri.to_file_path() {
            revalidate_open_uri(index, docs, client, uri, path).await;
        }
    }
}

async fn revalidate_open_uri(
    index: &Arc<WorkspaceIndex>,
    docs: &Arc<DocumentStore>,
    client: &Client,
    uri: Url,
    path: PathBuf,
) {
    let Some((kind, tree, rope, version)) = docs
        .docs
        .get(&uri)
        .map(|d| (d.kind, d.tree.clone(), d.rope.clone(), d.version))
    else {
        return;
    };
    let idx = Arc::clone(index);
    let diags = tokio::task::spawn_blocking(move || {
        let mut out = tree
            .as_ref()
            .map(|t| syntax_to_lsp_diagnostics(&extract_syntax_errors(t, &rope)))
            .unwrap_or_default();
        out.extend(semantic_diagnostics(&path, kind, &idx));
        out
    })
    .await
    .unwrap_or_default();
    client.publish_diagnostics(uri, diags, Some(version)).await;
}
