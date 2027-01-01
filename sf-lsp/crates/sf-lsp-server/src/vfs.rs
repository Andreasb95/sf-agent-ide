use dashmap::DashMap;
use ropey::Rope;
use sf_lsp_parser::{ParserError, SourceKind, compute_input_edit, lsp_position_to_byte_and_point};
use tokio_util::sync::CancellationToken;
use tower_lsp::lsp_types::{TextDocumentContentChangeEvent, Url};
use tree_sitter::Tree;

pub struct OpenDocument {
    pub kind: SourceKind,
    pub rope: Rope,
    pub tree: Option<Tree>,
    pub version: i32,
}

#[derive(Default)]
pub struct DocumentStore {
    pub docs: DashMap<Url, OpenDocument>,
    pub debounce_tokens: DashMap<Url, CancellationToken>,
}

impl DocumentStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancels any pending debounced job for `uri` and returns a fresh token.
    pub fn reset_debounce(&self, uri: &Url) -> CancellationToken {
        let token = CancellationToken::new();
        if let Some(old) = self.debounce_tokens.insert(uri.clone(), token.clone()) {
            old.cancel();
        }
        token
    }

    pub fn cancel_debounce(&self, uri: &Url) {
        if let Some((_, old)) = self.debounce_tokens.remove(uri) {
            old.cancel();
        }
    }
}

/// Applies incremental or full LSP content changes to `doc.rope` and `doc.tree`.
pub fn apply_content_changes(
    doc: &mut OpenDocument,
    changes: Vec<TextDocumentContentChangeEvent>,
) -> Result<(), ParserError> {
    for change in changes {
        if let Some(range) = change.range {
            let edit = compute_input_edit(
                &doc.rope,
                range.start.line,
                range.start.character,
                range.end.line,
                range.end.character,
                &change.text,
            )?;

            let (start_byte, _) =
                lsp_position_to_byte_and_point(&doc.rope, range.start.line, range.start.character)?;
            let (end_byte, _) =
                lsp_position_to_byte_and_point(&doc.rope, range.end.line, range.end.character)?;

            let start_char = doc.rope.byte_to_char(start_byte);
            let end_char = doc.rope.byte_to_char(end_byte);
            doc.rope.remove(start_char..end_char);
            doc.rope.insert(start_char, &change.text);

            if let Some(tree) = doc.tree.as_mut() {
                tree.edit(&edit);
            }
        } else {
            doc.rope = Rope::from_str(&change.text);
            doc.tree = None;
        }
    }
    Ok(())
}
