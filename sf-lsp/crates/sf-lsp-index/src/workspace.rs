use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use dashmap::DashMap;
use ignore::WalkBuilder;
use rayon::prelude::*;
use serde::Deserialize;
use sf_lsp_parser::apex::{ParsedVisibility, Span, extract_apex_symbols};
use sf_lsp_parser::lwc_html::{ParsedLwcHtml, extract_lwc_html_refs};
use sf_lsp_parser::lwc_js::{ParsedLwcMemberKind, ParsedSalesforceImportKind, extract_lwc_js_symbols};
use sf_lsp_parser::metadata_xml::{parse_field_meta, parse_lwc_meta, parse_object_meta};
use sf_lsp_parser::{IncrementalParser, SourceKind};
use thiserror::Error;
use tracing::debug;

use crate::dep_graph::{DepGraph, DepTarget};
use crate::ids::{CiName, FileId, LocationSpan, to_camel_case, to_kebab_case};
use crate::symbols::{
    ApexClassSymbol, ApexFieldSymbol, ApexMethodParam, ApexMethodSymbol, LwcBundle, LwcMember, LwcMemberKind,
    SObjectFieldSymbol, SObjectSymbol, SalesforceImportKind, SalesforceImportSymbol, Visibility,
    WireUsageSymbol,
};

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid sfdx-project.json: {0}")]
    SfdxConfig(#[from] serde_json::Error),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SfdxProjectJson {
    #[serde(default)]
    package_directories: Vec<PackageDirectory>,
}

#[derive(Debug, Deserialize)]
struct PackageDirectory {
    path: String,
}

#[derive(Debug, Clone, Default)]
pub struct WorkspaceStats {
    pub files_indexed: usize,
    pub apex_files: usize,
    pub lwc_bundles: usize,
    pub sobjects: usize,
    pub elapsed_ms: u128,
}

/// Concurrent workspace symbol & file index.
#[derive(Debug, Default)]
pub struct WorkspaceIndex {
    next_file_id: AtomicU32,
    pub files_by_path: DashMap<PathBuf, FileId>,
    pub paths_by_id: DashMap<FileId, PathBuf>,
    pub file_to_bundle: DashMap<FileId, String>,
    pub apex_classes: DashMap<CiName, ApexClassSymbol>,
    pub sobjects: DashMap<CiName, SObjectSymbol>,
    pub lwc_bundles: DashMap<String, LwcBundle>,
    pub lwc_html_refs: DashMap<FileId, ParsedLwcHtml>,
    pub dep_graph: DepGraph,
}

impl WorkspaceIndex {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Allocates or returns the stable `FileId` for a normalized path.
    pub fn intern_file(&self, path: PathBuf) -> FileId {
        if let Some(existing) = self.files_by_path.get(&path) {
            return *existing;
        }
        let id = FileId(self.next_file_id.fetch_add(1, Ordering::Relaxed) + 1);
        self.paths_by_id.insert(id, path.clone());
        self.files_by_path.insert(path, id);
        id
    }

    /// Resolves `sfdx-project.json` package directories (or falls back to `root`)
    /// and indexes all Salesforce artifacts in parallel using Rayon.
    pub fn discover_and_index(&self, root: &Path) -> Result<WorkspaceStats, IndexError> {
        let start = Instant::now();
        let search_roots = resolve_package_dirs(root)?;

        let mut candidate_files: Vec<(PathBuf, SourceKind)> = Vec::new();
        for dir in search_roots {
            if !dir.exists() {
                continue;
            }
            for entry in WalkBuilder::new(&dir)
                .hidden(true)
                .git_ignore(true)
                .build()
                .flatten()
            {
                let path = entry.path();
                if path.is_file()
                    && let Some(kind) = SourceKind::from_path(path)
                {
                    candidate_files.push((path.to_path_buf(), kind));
                }
            }
        }

        let apex_count = AtomicU32::new(0);
        candidate_files.par_iter().for_each(|(path, kind)| {
            let file_id = self.intern_file(path.clone());
            self.index_discovered_file(file_id, path, *kind, &apex_count);
        });

        let stats = WorkspaceStats {
            files_indexed: candidate_files.len(),
            apex_files: apex_count.load(Ordering::Relaxed) as usize,
            lwc_bundles: self.lwc_bundles.len(),
            sobjects: self.sobjects.len(),
            elapsed_ms: start.elapsed().as_millis(),
        };
        debug!(?stats, "workspace indexing complete");
        Ok(stats)
    }

    /// Re-indexes an in-memory source file (on open/change/save).
    /// Returns `true` if the file's externally visible `export_fingerprint` changed.
    pub fn reindex_source(&self, path: &Path, kind: SourceKind, source: &str) -> bool {
        let file_id = self.intern_file(path.to_path_buf());
        match kind {
            SourceKind::Apex => self.index_apex_content(file_id, path, source),
            SourceKind::LwcJs | SourceKind::LwcTs => {
                if let Some(bundle_name) = extract_lwc_bundle_name(path) {
                    self.index_lwc_js_content(file_id, &bundle_name, kind, source)
                } else {
                    false
                }
            }
            SourceKind::LwcHtml => {
                let old_fp = self
                    .lwc_bundles
                    .get(extract_lwc_bundle_name(path).as_deref().unwrap_or_default())
                    .map(|b| b.export_fingerprint)
                    .unwrap_or(0);
                if let Some(bundle_name) = extract_lwc_bundle_name(path) {
                    self.file_to_bundle.insert(file_id, bundle_name);
                }
                self.index_lwc_html_content(file_id, source);
                let _ = old_fp;
                false
            }
            _ => false,
        }
    }

    /// Returns all dependent `FileId`s that should be re-validated when `path` changes
    /// its externally visible `export_fingerprint`.
    #[must_use]
    pub fn dependent_files_for_source(&self, path: &Path, kind: SourceKind) -> Vec<FileId> {
        let Some(file_id) = self.files_by_path.get(path).map(|r| *r) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match kind {
            SourceKind::Apex => {
                for cls in self.apex_classes.iter() {
                    if cls.file == file_id {
                        out.extend(
                            self.dep_graph
                                .dependents_of(&DepTarget::ApexClass(cls.ci_name.clone())),
                        );
                        for m in &cls.methods {
                            out.extend(self.dep_graph.dependents_of(&DepTarget::ApexMethod {
                                class: cls.ci_name.clone(),
                                method: m.ci_name.clone(),
                            }));
                        }
                    }
                }
            }
            SourceKind::LwcJs | SourceKind::LwcTs => {
                if let Some(bundle_name) = self.file_to_bundle.get(&file_id) {
                    if let Some(bundle) = self.lwc_bundles.get(bundle_name.value())
                        && let Some(html_fid) = bundle.html_file
                    {
                        out.push(html_fid);
                    }
                    out.extend(
                        self.dep_graph
                            .dependents_of(&DepTarget::LwcBundle(bundle_name.value().clone())),
                    );
                }
            }
            _ => {}
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn index_discovered_file(&self, file_id: FileId, path: &Path, kind: SourceKind, apex_count: &AtomicU32) {
        match kind {
            SourceKind::Apex => {
                apex_count.fetch_add(1, Ordering::Relaxed);
                if let Ok(source) = fs::read_to_string(path) {
                    let _ = self.index_apex_content(file_id, path, &source);
                }
            }
            SourceKind::ObjectMetaXml => {
                if let Some(obj_name) = extract_object_name(path) {
                    let ci = CiName::new(&obj_name);
                    let label = fs::read_to_string(path)
                        .ok()
                        .and_then(|xml| parse_object_meta(&xml).ok())
                        .and_then(|m| m.label);
                    self.sobjects.entry(ci.clone()).or_insert_with(|| SObjectSymbol {
                        api_name: obj_name,
                        ci_name: ci,
                        file: Some(file_id),
                        label,
                        fields: DashMap::new(),
                    });
                }
            }
            SourceKind::FieldMetaXml => {
                if let Some(obj_name) = extract_object_name_from_field(path)
                    && let Ok(xml) = fs::read_to_string(path)
                    && let Ok(meta) = parse_field_meta(&xml)
                {
                    let obj_ci = CiName::new(&obj_name);
                    let obj = self
                        .sobjects
                        .entry(obj_ci.clone())
                        .or_insert_with(|| SObjectSymbol {
                            api_name: obj_name,
                            ci_name: obj_ci,
                            file: None,
                            label: None,
                            fields: DashMap::new(),
                        });
                    let field_name = if meta.full_name.is_empty() {
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .and_then(|n| n.strip_suffix(".field-meta.xml"))
                            .unwrap_or_default()
                            .to_string()
                    } else {
                        meta.full_name
                    };
                    if !field_name.is_empty() {
                        let f_ci = CiName::new(&field_name);
                        obj.fields.insert(
                            f_ci.clone(),
                            SObjectFieldSymbol {
                                api_name: field_name,
                                ci_name: f_ci,
                                field_type: meta.field_type,
                                label: meta.label,
                                file: file_id,
                            },
                        );
                    }
                }
            }
            SourceKind::LwcHtml
            | SourceKind::LwcJs
            | SourceKind::LwcTs
            | SourceKind::LwcCss
            | SourceKind::LwcMetaXml => {
                if let Some(bundle_name) = extract_lwc_bundle_name(path) {
                    self.file_to_bundle.insert(file_id, bundle_name.clone());
                    {
                        let mut bundle = self.ensure_lwc_bundle(&bundle_name);
                        match kind {
                            SourceKind::LwcHtml => bundle.html_file = Some(file_id),
                            SourceKind::LwcJs | SourceKind::LwcTs => bundle.js_file = Some(file_id),
                            SourceKind::LwcCss => bundle.css_file = Some(file_id),
                            SourceKind::LwcMetaXml => {
                                bundle.meta_file = Some(file_id);
                                if let Ok(xml) = fs::read_to_string(path)
                                    && let Ok(meta) = parse_lwc_meta(&xml)
                                {
                                    bundle.is_exposed = meta.is_exposed;
                                }
                            }
                            _ => {}
                        }
                    }
                    if matches!(kind, SourceKind::LwcJs | SourceKind::LwcTs)
                        && let Ok(source) = fs::read_to_string(path)
                    {
                        let _ = self.index_lwc_js_content(file_id, &bundle_name, kind, &source);
                    } else if kind == SourceKind::LwcHtml
                        && let Ok(source) = fs::read_to_string(path)
                    {
                        self.index_lwc_html_content(file_id, &source);
                    }
                }
            }
            SourceKind::ApexTrigger | SourceKind::Soql => {}
        }
    }

    fn ensure_lwc_bundle(&self, bundle_name: &str) -> dashmap::mapref::one::RefMut<'_, String, LwcBundle> {
        self.lwc_bundles
            .entry(bundle_name.to_string())
            .or_insert_with(|| LwcBundle {
                tag_name: format!("c-{}", to_kebab_case(bundle_name)),
                name: bundle_name.to_string(),
                js_file: None,
                html_file: None,
                css_file: None,
                meta_file: None,
                is_exposed: false,
                members: Vec::new(),
                salesforce_imports: Vec::new(),
                wire_usages: Vec::new(),
                export_fingerprint: 0,
            })
    }

    fn index_apex_content(&self, file_id: FileId, path: &Path, source: &str) -> bool {
        let Ok(mut parser) = IncrementalParser::new(SourceKind::Apex) else {
            return false;
        };
        let Ok(tree) = parser.parse_str(source, None) else {
            return false;
        };
        let classes = extract_apex_symbols(&tree, source);
        let mut fingerprint_changed = false;

        if classes.is_empty()
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let ci = CiName::new(stem);
            self.apex_classes
                .entry(ci.clone())
                .or_insert_with(|| ApexClassSymbol {
                    name: stem.to_string(),
                    ci_name: ci,
                    file: file_id,
                    visibility: Visibility::Public,
                    superclass: None,
                    interfaces: Vec::new(),
                    methods: Vec::new(),
                    fields: Vec::new(),
                    span: LocationSpan {
                        file: file_id,
                        start_line: 0,
                        start_col: 0,
                        end_line: 0,
                        end_col: 0,
                    },
                    export_fingerprint: 0,
                });
            return false;
        }

        for cls in classes {
            let ci = CiName::new(&cls.name);
            let old_fp = self
                .apex_classes
                .get(&ci)
                .map(|c| c.export_fingerprint)
                .unwrap_or(0);
            if old_fp != cls.export_fingerprint {
                fingerprint_changed = true;
            }

            let symbol = ApexClassSymbol {
                name: cls.name,
                ci_name: ci.clone(),
                file: file_id,
                visibility: map_visibility(cls.visibility),
                superclass: cls.superclass.as_deref().map(CiName::new),
                interfaces: cls.interfaces.iter().map(|i| CiName::new(i)).collect(),
                methods: cls
                    .methods
                    .into_iter()
                    .map(|m| ApexMethodSymbol {
                        ci_name: CiName::new(&m.name),
                        name: m.name,
                        visibility: map_visibility(m.visibility),
                        is_static: m.is_static,
                        is_aura_enabled: m.is_aura_enabled,
                        is_cacheable: m.is_cacheable,
                        return_type: m.return_type,
                        params: m
                            .params
                            .into_iter()
                            .map(|p| ApexMethodParam {
                                ci_name: CiName::new(&p.name),
                                name: p.name,
                                type_name: p.type_name,
                            })
                            .collect(),
                        span: span_to_loc(file_id, m.span),
                    })
                    .collect(),
                fields: cls
                    .fields
                    .into_iter()
                    .map(|f| ApexFieldSymbol {
                        ci_name: CiName::new(&f.name),
                        name: f.name,
                        type_name: f.type_name,
                        span: span_to_loc(file_id, f.span),
                    })
                    .collect(),
                span: span_to_loc(file_id, cls.span),
                export_fingerprint: cls.export_fingerprint,
            };
            self.apex_classes.insert(ci, symbol);
        }

        fingerprint_changed
    }

    fn index_lwc_js_content(
        &self,
        file_id: FileId,
        bundle_name: &str,
        kind: SourceKind,
        source: &str,
    ) -> bool {
        let Ok(mut parser) = IncrementalParser::new(kind) else {
            return false;
        };
        let Ok(tree) = parser.parse_str(source, None) else {
            return false;
        };
        let parsed = extract_lwc_js_symbols(&tree, source);
        self.file_to_bundle.insert(file_id, bundle_name.to_string());

        let mut deps = Vec::new();
        let imports: Vec<SalesforceImportSymbol> = parsed
            .salesforce_imports
            .into_iter()
            .map(|imp| {
                let kind = match imp.kind {
                    ParsedSalesforceImportKind::Apex {
                        class_name,
                        method_name,
                    } => {
                        let class_ci = CiName::new(&class_name);
                        let method_ci = CiName::new(&method_name);
                        deps.push(DepTarget::ApexClass(class_ci.clone()));
                        deps.push(DepTarget::ApexMethod {
                            class: class_ci.clone(),
                            method: method_ci.clone(),
                        });
                        SalesforceImportKind::Apex {
                            class_name: class_ci,
                            method_name: method_ci,
                        }
                    }
                    ParsedSalesforceImportKind::Schema {
                        object_name,
                        field_name,
                    } => {
                        let obj_ci = CiName::new(&object_name);
                        deps.push(DepTarget::SObject(obj_ci.clone()));
                        let field_ci = field_name.as_deref().map(CiName::new);
                        if let Some(ref f_ci) = field_ci {
                            deps.push(DepTarget::SObjectField {
                                object: obj_ci.clone(),
                                field: f_ci.clone(),
                            });
                        }
                        SalesforceImportKind::Schema {
                            object_name: obj_ci,
                            field_name: field_ci,
                        }
                    }
                };
                SalesforceImportSymbol {
                    local_name: imp.local_name,
                    module_path: imp.module_path,
                    kind,
                    span: span_to_loc(file_id, imp.span),
                }
            })
            .collect();

        self.dep_graph.set_dependencies(file_id, deps);

        let mut bundle = self.ensure_lwc_bundle(bundle_name);
        let old_fp = bundle.export_fingerprint;
        bundle.js_file = Some(file_id);
        bundle.members = parsed
            .members
            .into_iter()
            .map(|m| LwcMember {
                name: m.name,
                kind: match m.kind {
                    ParsedLwcMemberKind::Property => LwcMemberKind::Property,
                    ParsedLwcMemberKind::Getter => LwcMemberKind::Getter,
                    ParsedLwcMemberKind::Method => LwcMemberKind::Method,
                },
                is_api: m.is_api,
                span: span_to_loc(file_id, m.span),
            })
            .collect();
        bundle.salesforce_imports = imports;
        bundle.wire_usages = parsed
            .wire_usages
            .into_iter()
            .map(|w| WireUsageSymbol {
                target_identifier: w.target_identifier,
                param_keys: w.param_keys,
                span: span_to_loc(file_id, w.span),
            })
            .collect();
        bundle.export_fingerprint = parsed.export_fingerprint;

        old_fp != parsed.export_fingerprint
    }

    fn index_lwc_html_content(&self, file_id: FileId, source: &str) {
        let Ok(mut parser) = IncrementalParser::new(SourceKind::LwcHtml) else {
            return;
        };
        let Ok(tree) = parser.parse_str(source, None) else {
            return;
        };
        let parsed = extract_lwc_html_refs(&tree, source);
        let deps: Vec<DepTarget> = parsed
            .custom_tags
            .iter()
            .filter_map(|tag| tag.tag_name.strip_prefix("c-"))
            .map(|kebab| DepTarget::LwcBundle(to_camel_case(kebab)))
            .collect();
        self.dep_graph.set_dependencies(file_id, deps);
        self.lwc_html_refs.insert(file_id, parsed);
    }
}

fn map_visibility(vis: ParsedVisibility) -> Visibility {
    match vis {
        ParsedVisibility::Public => Visibility::Public,
        ParsedVisibility::Global => Visibility::Global,
        ParsedVisibility::Protected => Visibility::Protected,
        ParsedVisibility::Private => Visibility::Private,
    }
}

fn span_to_loc(file: FileId, span: Span) -> LocationSpan {
    LocationSpan {
        file,
        start_line: span.start_line,
        start_col: span.start_col,
        end_line: span.end_line,
        end_col: span.end_col,
    }
}

/// Parses `sfdx-project.json` if present, otherwise falls back to `root`.
pub fn resolve_package_dirs(root: &Path) -> Result<Vec<PathBuf>, IndexError> {
    let manifest_path = root.join("sfdx-project.json");
    if !manifest_path.exists() {
        return Ok(vec![root.to_path_buf()]);
    }
    let raw = fs::read_to_string(&manifest_path).map_err(|source| IndexError::Io {
        path: manifest_path,
        source,
    })?;
    let parsed: SfdxProjectJson = serde_json::from_str(&raw)?;
    if parsed.package_directories.is_empty() {
        return Ok(vec![root.to_path_buf()]);
    }
    Ok(parsed
        .package_directories
        .into_iter()
        .map(|d| root.join(d.path))
        .collect())
}

fn extract_lwc_bundle_name(path: &Path) -> Option<String> {
    path.parent()?.file_name()?.to_str().map(ToOwned::to_owned)
}

fn extract_object_name(path: &Path) -> Option<String> {
    let file_name = path.file_name()?.to_str()?;
    file_name.strip_suffix(".object-meta.xml").map(ToOwned::to_owned)
}

fn extract_object_name_from_field(path: &Path) -> Option<String> {
    let fields_dir = path.parent()?;
    let obj_dir = fields_dir.parent()?;
    obj_dir.file_name()?.to_str().map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_sfdx_workspace() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("sf_lsp_idx_test_{nanos}"));
        let base = root.join("force-app/main/default");
        fs::create_dir_all(base.join("classes")).expect("create classes");
        fs::create_dir_all(base.join("lwc/accountCard")).expect("create lwc");
        fs::create_dir_all(base.join("objects/Account/fields")).expect("create objects");

        fs::write(
            root.join("sfdx-project.json"),
            r#"{"packageDirectories":[{"path":"force-app","default":true}]}"#,
        )
        .expect("write sfdx-project.json");
        fs::write(
            base.join("classes/AccountController.cls"),
            r#"public class AccountController {
    @AuraEnabled(cacheable=true)
    public static List<Account> getAccounts(String searchKey) { return null; }
}"#,
        )
        .expect("write cls");
        fs::write(
            base.join("lwc/accountCard/accountCard.html"),
            "<template><p>{recordId}</p></template>",
        )
        .expect("write html");
        fs::write(
            base.join("lwc/accountCard/accountCard.js"),
            r#"import { LightningElement, api } from 'lwc';
import getAccounts from '@salesforce/apex/AccountController.getAccounts';
export default class AccountCard extends LightningElement {
    @api recordId;
}"#,
        )
        .expect("write js");
        fs::write(
            base.join("objects/Account/fields/Tier__c.field-meta.xml"),
            "<CustomField><fullName>Tier__c</fullName><type>Text</type></CustomField>",
        )
        .expect("write field xml");
        root
    }

    #[test]
    fn discovers_sfdx_workspace_and_cross_language_edges() {
        let root = make_temp_sfdx_workspace();
        let index = WorkspaceIndex::new();
        let stats = index.discover_and_index(&root).expect("index workspace");

        assert_eq!(stats.apex_files, 1);
        assert_eq!(stats.lwc_bundles, 1);
        assert_eq!(stats.sobjects, 1);

        {
            let cls = index
                .apex_classes
                .get(&CiName::new("accountcontroller"))
                .expect("AccountController");
            assert_eq!(cls.methods.len(), 1);
            assert!(cls.methods[0].is_aura_enabled);
            assert!(cls.methods[0].is_cacheable);
        }

        {
            let bundle = index.lwc_bundles.get("accountCard").expect("lwc bundle");
            assert_eq!(bundle.tag_name, "c-account-card");
            assert_eq!(bundle.members.len(), 1);
            assert_eq!(bundle.salesforce_imports.len(), 1);
        }

        // Verify reverse dependency: AccountController.getAccounts -> accountCard.js
        let dependents = index.dep_graph.dependents_of(&DepTarget::ApexMethod {
            class: CiName::new("AccountController"),
            method: CiName::new("getAccounts"),
        });
        assert_eq!(dependents.len(), 1);

        // Editing method body does NOT change export_fingerprint
        let cls_path = root.join("force-app/main/default/classes/AccountController.cls");
        let changed_body = index.reindex_source(
            &cls_path,
            SourceKind::Apex,
            r#"public class AccountController {
    @AuraEnabled(cacheable=true)
    public static List<Account> getAccounts(String searchKey) {
        System.debug('body edit only');
        return null;
    }
}"#,
        );
        assert!(!changed_body);

        // Removing cacheable=true DOES change export_fingerprint and finds dependent LWC JS
        let changed_sig = index.reindex_source(
            &cls_path,
            SourceKind::Apex,
            r#"public class AccountController {
    @AuraEnabled
    public static List<Account> getAccounts(String searchKey) { return null; }
}"#,
        );
        assert!(changed_sig);
        let affected = index.dependent_files_for_source(&cls_path, SourceKind::Apex);
        assert_eq!(affected.len(), 1);

        let _ = fs::remove_dir_all(&root);
    }
}
