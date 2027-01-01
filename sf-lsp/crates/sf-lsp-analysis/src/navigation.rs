use std::path::Path;

use ropey::Rope;
use sf_lsp_index::dep_graph::DepTarget;
use sf_lsp_index::symbols::{LwcMemberKind, SalesforceImportKind};
use sf_lsp_index::{CiName, FileId, LocationSpan, WorkspaceIndex, to_camel_case, to_kebab_case};
use sf_lsp_parser::SourceKind;
use tower_lsp::lsp_types::{DocumentSymbol, Location, Position, Range, SymbolInformation, SymbolKind, Url};

fn loc_span_to_range(span: &LocationSpan) -> Range {
    let start = Position::new(span.start_line, span.start_col);
    let mut end = Position::new(span.end_line, span.end_col);
    if end == start {
        end.character = end.character.saturating_add(1);
    }
    Range::new(start, end)
}

fn loc_span_to_location(span: &LocationSpan, index: &WorkspaceIndex) -> Option<Location> {
    let path = index.paths_by_id.get(&span.file)?;
    let uri = Url::from_file_path(path.value()).ok()?;
    Some(Location::new(uri, loc_span_to_range(span)))
}

fn pos_in_span(pos: Position, span: &LocationSpan) -> bool {
    pos_in_coords(pos, span.start_line, span.start_col, span.end_line, span.end_col)
}

fn pos_in_coords(pos: Position, sl: u32, sc: u32, el: u32, ec: u32) -> bool {
    if pos.line < sl || pos.line > el {
        return false;
    }
    if pos.line == sl && pos.character < sc {
        return false;
    }
    if pos.line == el && pos.character > ec {
        return false;
    }
    true
}

fn word_at_position(rope: &Rope, pos: Position) -> Option<String> {
    let line_idx = pos.line as usize;
    if line_idx >= rope.len_lines() {
        return None;
    }
    let line = rope.line(line_idx).to_string();
    let chars: Vec<char> = line.chars().collect();
    let mut idx = (pos.character as usize).min(chars.len());
    if idx == chars.len() && idx > 0 {
        idx -= 1;
    }
    if idx >= chars.len() || !(chars[idx].is_ascii_alphanumeric() || chars[idx] == '_' || chars[idx] == '-') {
        if idx > 0
            && (chars[idx - 1].is_ascii_alphanumeric() || chars[idx - 1] == '_' || chars[idx - 1] == '-')
        {
            idx -= 1;
        } else {
            return None;
        }
    }
    let mut start = idx;
    while start > 0
        && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_' || chars[start - 1] == '-')
    {
        start -= 1;
    }
    let mut end = idx;
    while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_' || chars[end] == '-')
    {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

#[allow(deprecated)]
fn make_document_symbol(
    name: String,
    detail: Option<String>,
    kind: SymbolKind,
    range: Range,
    selection_range: Range,
    children: Option<Vec<DocumentSymbol>>,
) -> DocumentSymbol {
    DocumentSymbol {
        name,
        detail,
        kind,
        tags: None,
        deprecated: None,
        range,
        selection_range,
        children,
    }
}

/// Returns hierarchical document symbols for an Apex, LWC JS/TS, or LWC HTML file.
#[must_use]
pub fn document_symbols(path: &Path, kind: SourceKind, index: &WorkspaceIndex) -> Vec<DocumentSymbol> {
    let Some(file_id_ref) = index.files_by_path.get(path) else {
        return Vec::new();
    };
    let file_id = *file_id_ref;

    match kind {
        SourceKind::Apex => {
            let mut out = Vec::new();
            for cls in index.apex_classes.iter() {
                if cls.file != file_id {
                    continue;
                }
                let mut children = Vec::new();
                for f in &cls.fields {
                    let r = loc_span_to_range(&f.span);
                    children.push(make_document_symbol(
                        f.name.clone(),
                        Some(f.type_name.clone()),
                        SymbolKind::FIELD,
                        r,
                        r,
                        None,
                    ));
                }
                for m in &cls.methods {
                    let r = loc_span_to_range(&m.span);
                    let detail = if m.is_aura_enabled {
                        Some(format!("@AuraEnabled {}", m.return_type))
                    } else {
                        Some(m.return_type.clone())
                    };
                    children.push(make_document_symbol(
                        m.name.clone(),
                        detail,
                        SymbolKind::METHOD,
                        r,
                        r,
                        None,
                    ));
                }
                let r = loc_span_to_range(&cls.span);
                out.push(make_document_symbol(
                    cls.name.clone(),
                    None,
                    SymbolKind::CLASS,
                    r,
                    r,
                    Some(children),
                ));
            }
            out
        }
        SourceKind::LwcJs | SourceKind::LwcTs => {
            let Some(bundle_name) = index.file_to_bundle.get(&file_id) else {
                return Vec::new();
            };
            let Some(bundle) = index.lwc_bundles.get(bundle_name.value()) else {
                return Vec::new();
            };
            let children: Vec<DocumentSymbol> = bundle
                .members
                .iter()
                .map(|m| {
                    let r = loc_span_to_range(&m.span);
                    let sym_kind = match m.kind {
                        LwcMemberKind::Property | LwcMemberKind::Getter => SymbolKind::PROPERTY,
                        LwcMemberKind::Method => SymbolKind::METHOD,
                    };
                    let detail = m.is_api.then(|| "@api".to_string());
                    make_document_symbol(m.name.clone(), detail, sym_kind, r, r, None)
                })
                .collect();

            let r = Range::new(Position::new(0, 0), Position::new(0, 1));
            vec![make_document_symbol(
                bundle.name.clone(),
                Some(bundle.tag_name.clone()),
                SymbolKind::CLASS,
                r,
                r,
                Some(children),
            )]
        }
        SourceKind::LwcHtml => {
            let Some(html) = index.lwc_html_refs.get(&file_id) else {
                return Vec::new();
            };
            html.custom_tags
                .iter()
                .map(|tag| {
                    let r = Range::new(
                        Position::new(tag.span.start_line, tag.span.start_col),
                        Position::new(tag.span.end_line, tag.span.end_col),
                    );
                    make_document_symbol(
                        tag.tag_name.clone(),
                        Some("LWC Component".to_string()),
                        SymbolKind::INTERFACE,
                        r,
                        r,
                        None,
                    )
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Searches indexed Apex classes/methods, LWC bundles/@api members, and SObjects/fields.
#[must_use]
#[allow(deprecated)]
pub fn workspace_symbols(query: &str, index: &WorkspaceIndex) -> Vec<SymbolInformation> {
    let q = query.to_ascii_lowercase();
    let mut results = Vec::new();

    for cls in index.apex_classes.iter() {
        if (q.is_empty() || cls.name.to_ascii_lowercase().contains(&q))
            && let Some(loc) = loc_span_to_location(&cls.span, index)
        {
            results.push(SymbolInformation {
                name: cls.name.clone(),
                kind: SymbolKind::CLASS,
                tags: None,
                deprecated: None,
                location: loc,
                container_name: None,
            });
        }
        for m in &cls.methods {
            if (q.is_empty() || m.name.to_ascii_lowercase().contains(&q))
                && let Some(loc) = loc_span_to_location(&m.span, index)
            {
                results.push(SymbolInformation {
                    name: m.name.clone(),
                    kind: SymbolKind::METHOD,
                    tags: None,
                    deprecated: None,
                    location: loc,
                    container_name: Some(cls.name.clone()),
                });
            }
        }
    }

    for bundle in index.lwc_bundles.iter() {
        if q.is_empty()
            || bundle.name.to_ascii_lowercase().contains(&q)
            || bundle.tag_name.to_ascii_lowercase().contains(&q)
        {
            let target_file = bundle.js_file.or(bundle.html_file);
            if let Some(fid) = target_file
                && let Some(loc) = loc_span_to_location(
                    &LocationSpan {
                        file: fid,
                        start_line: 0,
                        start_col: 0,
                        end_line: 0,
                        end_col: 1,
                    },
                    index,
                )
            {
                results.push(SymbolInformation {
                    name: bundle.tag_name.clone(),
                    kind: SymbolKind::MODULE,
                    tags: None,
                    deprecated: None,
                    location: loc,
                    container_name: Some(bundle.name.clone()),
                });
            }
        }
        for m in &bundle.members {
            if m.is_api
                && (q.is_empty() || m.name.to_ascii_lowercase().contains(&q))
                && let Some(loc) = loc_span_to_location(&m.span, index)
            {
                results.push(SymbolInformation {
                    name: m.name.clone(),
                    kind: SymbolKind::PROPERTY,
                    tags: None,
                    deprecated: None,
                    location: loc,
                    container_name: Some(bundle.name.clone()),
                });
            }
        }
    }

    for obj in index.sobjects.iter() {
        if (q.is_empty() || obj.api_name.to_ascii_lowercase().contains(&q))
            && let Some(fid) = obj.file
            && let Some(loc) = loc_span_to_location(
                &LocationSpan {
                    file: fid,
                    start_line: 0,
                    start_col: 0,
                    end_line: 0,
                    end_col: 1,
                },
                index,
            )
        {
            results.push(SymbolInformation {
                name: obj.api_name.clone(),
                kind: SymbolKind::STRUCT,
                tags: None,
                deprecated: None,
                location: loc,
                container_name: Some("SObject".to_string()),
            });
        }
    }

    results
}

/// Cross-language Go-to-Definition for LWC HTML, LWC JS/TS, and Apex.
#[must_use]
pub fn goto_definition(
    path: &Path,
    pos: Position,
    kind: SourceKind,
    rope: &Rope,
    index: &WorkspaceIndex,
) -> Option<Location> {
    let file_id = *index.files_by_path.get(path)?;

    match kind {
        SourceKind::LwcHtml => {
            let html = index.lwc_html_refs.get(&file_id)?;

            // 1. Check {expression} -> owning bundle JS member
            for expr in &html.expressions {
                if pos_in_coords(
                    pos,
                    expr.span.start_line,
                    expr.span.start_col,
                    expr.span.end_line,
                    expr.span.end_col,
                ) {
                    let bundle_name = index.file_to_bundle.get(&file_id)?;
                    let bundle = index.lwc_bundles.get(bundle_name.value())?;
                    let member = bundle.members.iter().find(|m| m.name == expr.identifier)?;
                    return loc_span_to_location(&member.span, index);
                }
            }

            // 2. Check <c-child> tag or its attributes -> child LWC bundle / @api member
            for tag in &html.custom_tags {
                let child_name = tag
                    .tag_name
                    .strip_prefix("c-")
                    .map(to_camel_case)
                    .unwrap_or_default();
                if pos_in_coords(
                    pos,
                    tag.span.start_line,
                    tag.span.start_col,
                    tag.span.end_line,
                    tag.span.end_col,
                ) {
                    let child = index.lwc_bundles.get(&child_name)?;
                    let target_file = child.js_file.or(child.html_file)?;
                    return loc_span_to_location(
                        &LocationSpan {
                            file: target_file,
                            start_line: 0,
                            start_col: 0,
                            end_line: 0,
                            end_col: 1,
                        },
                        index,
                    );
                }
                for attr in &tag.attributes {
                    if pos_in_coords(
                        pos,
                        attr.name_span.start_line,
                        attr.name_span.start_col,
                        attr.name_span.end_line,
                        attr.name_span.end_col,
                    ) {
                        let camel_attr = to_camel_case(&attr.name);
                        let child = index.lwc_bundles.get(&child_name)?;
                        let api_member = child.members.iter().find(|m| m.is_api && m.name == camel_attr)?;
                        return loc_span_to_location(&api_member.span, index);
                    }
                }
            }
            None
        }
        SourceKind::LwcJs | SourceKind::LwcTs => {
            let bundle_name = index.file_to_bundle.get(&file_id)?;
            let bundle = index.lwc_bundles.get(bundle_name.value())?;

            // 1. Cursor on @salesforce/* import path
            for imp in &bundle.salesforce_imports {
                if pos_in_span(pos, &imp.span) {
                    match &imp.kind {
                        SalesforceImportKind::Apex {
                            class_name,
                            method_name,
                        } => {
                            let cls = index.apex_classes.get(class_name)?;
                            let method = cls.methods.iter().find(|m| &m.ci_name == method_name)?;
                            return loc_span_to_location(&method.span, index);
                        }
                        SalesforceImportKind::Schema {
                            object_name,
                            field_name,
                        } => {
                            let obj = index.sobjects.get(object_name)?;
                            if let Some(f_ci) = field_name {
                                let field = obj.fields.get(f_ci)?;
                                return loc_span_to_location(
                                    &LocationSpan {
                                        file: field.file,
                                        start_line: 0,
                                        start_col: 0,
                                        end_line: 0,
                                        end_col: 1,
                                    },
                                    index,
                                );
                            }
                            let fid = obj.file?;
                            return loc_span_to_location(
                                &LocationSpan {
                                    file: fid,
                                    start_line: 0,
                                    start_col: 0,
                                    end_line: 0,
                                    end_col: 1,
                                },
                                index,
                            );
                        }
                    }
                }
            }

            // 2. Cursor on local identifier referencing an imported Apex method or class member
            let word = word_at_position(rope, pos)?;
            for imp in &bundle.salesforce_imports {
                if imp.local_name == word
                    && let SalesforceImportKind::Apex {
                        class_name,
                        method_name,
                    } = &imp.kind
                {
                    let cls = index.apex_classes.get(class_name)?;
                    let method = cls.methods.iter().find(|m| &m.ci_name == method_name)?;
                    return loc_span_to_location(&method.span, index);
                }
            }
            if let Some(member) = bundle.members.iter().find(|m| m.name == word) {
                return loc_span_to_location(&member.span, index);
            }
            None
        }
        SourceKind::Apex => {
            let word = word_at_position(rope, pos)?;
            let ci = CiName::new(&word);
            if let Some(cls) = index.apex_classes.get(&ci) {
                return loc_span_to_location(&cls.span, index);
            }
            for cls in index.apex_classes.iter() {
                if cls.file == file_id {
                    if let Some(m) = cls.methods.iter().find(|m| m.ci_name == ci) {
                        return loc_span_to_location(&m.span, index);
                    }
                    if let Some(f) = cls.fields.iter().find(|f| f.ci_name == ci) {
                        return loc_span_to_location(&f.span, index);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Cross-language Find-References using `DepGraph` and indexed symbol occurrences.
#[must_use]
pub fn find_references(
    path: &Path,
    pos: Position,
    kind: SourceKind,
    rope: &Rope,
    index: &WorkspaceIndex,
) -> Vec<Location> {
    let Some(file_id) = index.files_by_path.get(path).map(|r| *r) else {
        return Vec::new();
    };
    let mut locations = Vec::new();

    match kind {
        SourceKind::Apex => {
            let Some(word) = word_at_position(rope, pos) else {
                return locations;
            };
            let word_ci = CiName::new(&word);

            // Find owning class for this file
            let owning_class = index
                .apex_classes
                .iter()
                .find(|c| c.file == file_id)
                .map(|c| c.ci_name.clone());

            if let Some(cls_ci) = owning_class {
                let target = if cls_ci == word_ci {
                    DepTarget::ApexClass(cls_ci.clone())
                } else {
                    DepTarget::ApexMethod {
                        class: cls_ci.clone(),
                        method: word_ci.clone(),
                    }
                };
                for dep_file in index.dep_graph.dependents_of(&target) {
                    if let Some(bundle_name) = index.file_to_bundle.get(&dep_file)
                        && let Some(bundle) = index.lwc_bundles.get(bundle_name.value())
                    {
                        for imp in &bundle.salesforce_imports {
                            let matched = match (&target, &imp.kind) {
                                (DepTarget::ApexClass(c), SalesforceImportKind::Apex { class_name, .. }) => {
                                    c == class_name
                                }
                                (
                                    DepTarget::ApexMethod { class, method },
                                    SalesforceImportKind::Apex {
                                        class_name,
                                        method_name,
                                    },
                                ) => class == class_name && method == method_name,
                                _ => false,
                            };
                            if matched && let Some(loc) = loc_span_to_location(&imp.span, index) {
                                locations.push(loc);
                            }
                        }
                    }
                }
            }
        }
        SourceKind::LwcJs | SourceKind::LwcTs => {
            let Some(bundle_name) = index.file_to_bundle.get(&file_id).map(|b| b.clone()) else {
                return locations;
            };
            let Some(word) = word_at_position(rope, pos) else {
                return locations;
            };

            if let Some(bundle) = index.lwc_bundles.get(&bundle_name) {
                // 1. References inside the bundle's own HTML template ({expr})
                if let Some(html_fid) = bundle.html_file
                    && let Some(html) = index.lwc_html_refs.get(&html_fid)
                {
                    for expr in &html.expressions {
                        if expr.identifier == word
                            && let Some(loc) = loc_span_to_location(
                                &LocationSpan {
                                    file: html_fid,
                                    start_line: expr.span.start_line,
                                    start_col: expr.span.start_col,
                                    end_line: expr.span.end_line,
                                    end_col: expr.span.end_col,
                                },
                                index,
                            )
                        {
                            locations.push(loc);
                        }
                    }
                }

                // 2. If it's an @api member, find <c-bundle kebab-attr=...> in parent HTML files
                let is_api = bundle.members.iter().any(|m| m.is_api && m.name == word);
                if is_api {
                    let kebab_attr = to_kebab_case(&word);
                    let expected_tag = format!("c-{}", to_kebab_case(&bundle_name));
                    for dep_fid in index
                        .dep_graph
                        .dependents_of(&DepTarget::LwcBundle(bundle_name.clone()))
                    {
                        if let Some(html) = index.lwc_html_refs.get(&dep_fid) {
                            for tag in &html.custom_tags {
                                if tag.tag_name == expected_tag {
                                    for attr in &tag.attributes {
                                        if attr.name == kebab_attr
                                            && let Some(loc) = loc_span_to_location(
                                                &LocationSpan {
                                                    file: dep_fid,
                                                    start_line: attr.name_span.start_line,
                                                    start_col: attr.name_span.start_col,
                                                    end_line: attr.name_span.end_line,
                                                    end_col: attr.name_span.end_col,
                                                },
                                                index,
                                            )
                                        {
                                            locations.push(loc);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    let _ = FileId(0); // keep FileId in scope cleanly
    locations
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_cross_lang_workspace() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("sf_lsp_nav_test_{nanos}"));
        let base = root.join("force-app/main/default");
        fs::create_dir_all(base.join("classes")).expect("classes");
        fs::create_dir_all(base.join("lwc/parentComp")).expect("parentComp");
        fs::create_dir_all(base.join("lwc/childCard")).expect("childCard");

        fs::write(
            root.join("sfdx-project.json"),
            r#"{"packageDirectories":[{"path":"force-app","default":true}]}"#,
        )
        .expect("sfdx-project");
        fs::write(
            base.join("classes/AccountCtrl.cls"),
            r#"public class AccountCtrl {
    @AuraEnabled(cacheable=true)
    public static List<Account> fetchAll() { return null; }
}"#,
        )
        .expect("cls");
        fs::write(
            base.join("lwc/childCard/childCard.js"),
            r#"import { LightningElement, api } from 'lwc';
export default class ChildCard extends LightningElement {
    @api recordId;
}"#,
        )
        .expect("child js");
        fs::write(
            base.join("lwc/parentComp/parentComp.js"),
            r#"import { LightningElement } from 'lwc';
import fetchAll from '@salesforce/apex/AccountCtrl.fetchAll';
export default class ParentComp extends LightningElement {
    greeting = 'Hello';
}"#,
        )
        .expect("parent js");
        fs::write(
            base.join("lwc/parentComp/parentComp.html"),
            r#"<template>
    <p>{greeting}</p>
    <c-child-card record-id={greeting}></c-child-card>
</template>"#,
        )
        .expect("parent html");
        root
    }

    #[test]
    fn resolves_cross_language_goto_definition_and_references() {
        let root = make_cross_lang_workspace();
        let index = WorkspaceIndex::new();
        index.discover_and_index(&root).expect("index");

        let base = root.join("force-app/main/default");
        let html_path = base.join("lwc/parentComp/parentComp.html");
        let html_rope = Rope::from_str(&fs::read_to_string(&html_path).expect("read html"));

        // 1. HTML {greeting} -> parentComp.js
        let loc_expr = goto_definition(
            &html_path,
            Position::new(1, 9),
            SourceKind::LwcHtml,
            &html_rope,
            &index,
        )
        .expect("goto greeting");
        assert!(loc_expr.uri.path().ends_with("parentComp.js"));

        // 2. HTML <c-child-card record-id=...> -> childCard.js @api recordId
        let loc_api = goto_definition(
            &html_path,
            Position::new(2, 20),
            SourceKind::LwcHtml,
            &html_rope,
            &index,
        )
        .expect("goto @api recordId");
        assert!(loc_api.uri.path().ends_with("childCard.js"));

        // 3. JS @salesforce/apex/AccountCtrl.fetchAll -> AccountCtrl.cls
        let js_path = base.join("lwc/parentComp/parentComp.js");
        let js_rope = Rope::from_str(&fs::read_to_string(&js_path).expect("read js"));
        let loc_apex = goto_definition(
            &js_path,
            Position::new(1, 30),
            SourceKind::LwcJs,
            &js_rope,
            &index,
        )
        .expect("goto AccountCtrl.fetchAll");
        assert!(loc_apex.uri.path().ends_with("AccountCtrl.cls"));

        // 4. Find references from AccountCtrl.cls fetchAll -> parentComp.js
        let cls_path = base.join("classes/AccountCtrl.cls");
        let cls_rope = Rope::from_str(&fs::read_to_string(&cls_path).expect("read cls"));
        let refs = find_references(
            &cls_path,
            Position::new(2, 34),
            SourceKind::Apex,
            &cls_rope,
            &index,
        );
        assert_eq!(refs.len(), 1);
        assert!(refs[0].uri.path().ends_with("parentComp.js"));

        // 5. Workspace symbols finds AccountCtrl, fetchAll, c-child-card, recordId
        let ws_syms = workspace_symbols("fetchAll", &index);
        assert_eq!(ws_syms.len(), 1);
        assert_eq!(ws_syms[0].name, "fetchAll");

        let _ = fs::remove_dir_all(&root);
    }
}
