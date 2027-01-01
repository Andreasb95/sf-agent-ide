use std::collections::HashSet;
use std::path::Path;

use sf_lsp_index::symbols::{SalesforceImportKind, Visibility};
use sf_lsp_index::{LocationSpan, WorkspaceIndex, to_camel_case};
use sf_lsp_parser::SourceKind;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, DiagnosticTag, Position, Range};

fn make_diag(
    range: Range,
    severity: DiagnosticSeverity,
    message: String,
    tags: Option<Vec<DiagnosticTag>>,
) -> Diagnostic {
    Diagnostic {
        range,
        severity: Some(severity),
        code: None,
        code_description: None,
        source: Some("sf-lsp".to_string()),
        message,
        related_information: None,
        tags,
        data: None,
    }
}

fn span_to_range(span: &LocationSpan) -> Range {
    Range::new(
        Position::new(span.start_line, span.start_col),
        Position::new(span.end_line, span.end_col),
    )
}

/// Computes cross-language semantic diagnostics for LWC HTML and LWC JS/TS files.
#[must_use]
pub fn semantic_diagnostics(path: &Path, kind: SourceKind, index: &WorkspaceIndex) -> Vec<Diagnostic> {
    let Some(file_id) = index.files_by_path.get(path).map(|r| *r) else {
        return Vec::new();
    };

    match kind {
        SourceKind::LwcHtml => validate_lwc_html(file_id, index),
        SourceKind::LwcJs | SourceKind::LwcTs => validate_lwc_js(file_id, index),
        _ => Vec::new(),
    }
}

fn validate_lwc_html(file_id: sf_lsp_index::FileId, index: &WorkspaceIndex) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some(html) = index.lwc_html_refs.get(&file_id) else {
        return diags;
    };

    // 1. Flag deprecated directives (if:true / if:false) and collect for:item / for:index loop vars
    let mut loop_vars: HashSet<String> = HashSet::new();
    for dir in &html.directives {
        if dir.name == "if:true" || dir.name == "if:false" {
            let r = Range::new(
                Position::new(dir.name_span.start_line, dir.name_span.start_col),
                Position::new(dir.name_span.end_line, dir.name_span.end_col),
            );
            diags.push(make_diag(
                r,
                DiagnosticSeverity::WARNING,
                format!(
                    "Deprecated directive `{}`: prefer `lwc:if` / `lwc:elseif` / `lwc:else`",
                    dir.name
                ),
                Some(vec![DiagnosticTag::DEPRECATED]),
            ));
        } else if (dir.name == "for:item" || dir.name == "for:index")
            && let Some(val) = &dir.value
        {
            let cleaned = val.trim_matches(|c| c == '"' || c == '\'').trim();
            if !cleaned.is_empty() {
                loop_vars.insert(cleaned.to_string());
            }
        }
    }

    // 2. Validate <c-*> custom component tags and kebab-case @api attributes
    for tag in &html.custom_tags {
        let Some(kebab_name) = tag.tag_name.strip_prefix("c-") else {
            continue;
        };
        let camel_name = to_camel_case(kebab_name);
        let tag_range = Range::new(
            Position::new(tag.span.start_line, tag.span.start_col),
            Position::new(tag.span.end_line, tag.span.end_col),
        );

        let Some(child_bundle) = index.lwc_bundles.get(&camel_name) else {
            diags.push(make_diag(
                tag_range,
                DiagnosticSeverity::ERROR,
                format!("Unknown LWC component `<{}>`", tag.tag_name),
                None,
            ));
            continue;
        };

        for attr in &tag.attributes {
            if is_standard_lwc_attribute(&attr.name) {
                continue;
            }
            let camel_attr = to_camel_case(&attr.name);
            let has_api = child_bundle
                .members
                .iter()
                .any(|m| m.is_api && m.name == camel_attr);
            if !has_api {
                let attr_range = Range::new(
                    Position::new(attr.name_span.start_line, attr.name_span.start_col),
                    Position::new(attr.name_span.end_line, attr.name_span.end_col),
                );
                diags.push(make_diag(
                    attr_range,
                    DiagnosticSeverity::WARNING,
                    format!(
                        "`{}` is not an `@api` property on `<{}>` (expected `@api {}`)",
                        attr.name, tag.tag_name, camel_attr
                    ),
                    None,
                ));
            }
        }
    }

    // 3. Validate {expression} references against the owning JS/TS controller
    if let Some(bundle_name) = index.file_to_bundle.get(&file_id)
        && let Some(bundle) = index.lwc_bundles.get(bundle_name.value())
        && bundle.js_file.is_some()
    {
        for expr in &html.expressions {
            if loop_vars.contains(&expr.identifier) {
                continue;
            }
            let exists = bundle.members.iter().any(|m| m.name == expr.identifier);
            if !exists {
                let r = Range::new(
                    Position::new(expr.span.start_line, expr.span.start_col),
                    Position::new(expr.span.end_line, expr.span.end_col),
                );
                diags.push(make_diag(
                    r,
                    DiagnosticSeverity::ERROR,
                    format!(
                        "Property or method `{}` does not exist on `{}`",
                        expr.identifier, bundle.name
                    ),
                    None,
                ));
            }
        }
    }

    diags
}

fn validate_lwc_js(file_id: sf_lsp_index::FileId, index: &WorkspaceIndex) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some(bundle_name) = index.file_to_bundle.get(&file_id) else {
        return diags;
    };
    let Some(bundle) = index.lwc_bundles.get(bundle_name.value()) else {
        return diags;
    };

    // 1. Validate @salesforce/apex/... and @salesforce/schema/... imports
    for imp in &bundle.salesforce_imports {
        let r = span_to_range(&imp.span);
        match &imp.kind {
            SalesforceImportKind::Apex {
                class_name,
                method_name,
            } => {
                let Some(cls) = index.apex_classes.get(class_name) else {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::ERROR,
                        format!("Apex class `{class_name}` not found in workspace"),
                        None,
                    ));
                    continue;
                };
                let Some(method) = cls.methods.iter().find(|m| &m.ci_name == method_name) else {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::ERROR,
                        format!("Method `{method_name}` not found on Apex class `{}`", cls.name),
                        None,
                    ));
                    continue;
                };
                if !matches!(method.visibility, Visibility::Public | Visibility::Global) {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::ERROR,
                        format!(
                            "Apex method `{}.{}` must be `public` or `global` to import in LWC",
                            cls.name, method.name
                        ),
                        None,
                    ));
                }
                if !method.is_aura_enabled {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::ERROR,
                        format!(
                            "Apex method `{}.{}` must be annotated with `@AuraEnabled`",
                            cls.name, method.name
                        ),
                        None,
                    ));
                }
            }
            SalesforceImportKind::Schema {
                object_name,
                field_name,
            } => {
                if index.sobjects.is_empty() {
                    continue;
                }
                let Some(obj) = index.sobjects.get(object_name) else {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::WARNING,
                        format!("SObject `{object_name}` metadata not found in workspace"),
                        None,
                    ));
                    continue;
                };
                if let Some(f_ci) = field_name
                    && !obj.fields.is_empty()
                    && !obj.fields.contains_key(f_ci)
                {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::WARNING,
                        format!("Field `{f_ci}` not found on SObject `{}`", obj.api_name),
                        None,
                    ));
                }
            }
        }
    }

    // 2. Validate @wire(apexMethod, { paramName: '$reactiveProp' })
    for wire in &bundle.wire_usages {
        let r = span_to_range(&wire.span);

        // Verify reactive '$prop' references exist on the controller
        for (_, reactive) in &wire.param_keys {
            if let Some(prop_name) = reactive
                && !bundle.members.iter().any(|m| m.name == *prop_name)
            {
                diags.push(make_diag(
                    r,
                    DiagnosticSeverity::WARNING,
                    format!(
                        "Reactive `@wire` property `${prop_name}` is not defined on `{}`",
                        bundle.name
                    ),
                    None,
                ));
            }
        }

        // Cross-check against imported Apex method if applicable
        if let Some(imp) = bundle
            .salesforce_imports
            .iter()
            .find(|i| i.local_name == wire.target_identifier)
            && let SalesforceImportKind::Apex {
                class_name,
                method_name,
            } = &imp.kind
            && let Some(cls) = index.apex_classes.get(class_name)
            && let Some(method) = cls.methods.iter().find(|m| &m.ci_name == method_name)
        {
            if !method.is_cacheable {
                diags.push(make_diag(
                    r,
                    DiagnosticSeverity::ERROR,
                    format!(
                        "`{}.{}` must have `@AuraEnabled(cacheable=true)` to be used with `@wire`",
                        cls.name, method.name
                    ),
                    None,
                ));
            }
            for (key, _) in &wire.param_keys {
                let param_exists = method.params.iter().any(|p| p.name.eq_ignore_ascii_case(key));
                if !param_exists {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::WARNING,
                        format!(
                            "`@wire` parameter `{key}` does not match any parameter of `{}.{}`",
                            cls.name, method.name
                        ),
                        None,
                    ));
                }
            }
            for p in &method.params {
                let supplied = wire
                    .param_keys
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case(&p.name));
                if !supplied {
                    diags.push(make_diag(
                        r,
                        DiagnosticSeverity::WARNING,
                        format!(
                            "Missing `@wire` parameter `{}` required by `{}.{}`",
                            p.name, cls.name, method.name
                        ),
                        None,
                    ));
                }
            }
        }
    }

    diags
}

fn is_standard_lwc_attribute(name: &str) -> bool {
    matches!(
        name,
        "class" | "style" | "id" | "slot" | "key" | "title" | "role" | "tabindex" | "name" | "value"
    ) || name.starts_with("if:")
        || name.starts_with("lwc:")
        || name.starts_with("for:")
        || name.starts_with("data-")
        || name.starts_with("aria-")
        || name.starts_with("on")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_validation_workspace() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("sf_lsp_diag_test_{nanos}"));
        let base = root.join("force-app/main/default");
        fs::create_dir_all(base.join("classes")).expect("classes");
        fs::create_dir_all(base.join("lwc/childWidget")).expect("childWidget");
        fs::create_dir_all(base.join("lwc/parentView")).expect("parentView");

        fs::write(
            root.join("sfdx-project.json"),
            r#"{"packageDirectories":[{"path":"force-app","default":true}]}"#,
        )
        .expect("sfdx");
        fs::write(
            base.join("classes/NonCacheableCtrl.cls"),
            r#"public class NonCacheableCtrl {
    @AuraEnabled
    public static String loadData(String accountId) { return 'ok'; }
}"#,
        )
        .expect("cls");
        fs::write(
            base.join("lwc/childWidget/childWidget.js"),
            r#"import { LightningElement, api } from 'lwc';
export default class ChildWidget extends LightningElement {
    @api recordId;
}"#,
        )
        .expect("child js");
        fs::write(
            base.join("lwc/parentView/parentView.js"),
            r#"import { LightningElement, wire } from 'lwc';
import loadData from '@salesforce/apex/NonCacheableCtrl.loadData';
export default class ParentView extends LightningElement {
    @wire(loadData, { wrongParam: '$missingProp' })
    wiredData;
}"#,
        )
        .expect("parent js");
        fs::write(
            base.join("lwc/parentView/parentView.html"),
            r#"<template if:true={undefinedFlag}>
    <c-child-widget unknown-prop="1"></c-child-widget>
    <c-does-not-exist></c-does-not-exist>
</template>"#,
        )
        .expect("parent html");
        root
    }

    #[test]
    fn validates_lwc_html_and_wire_against_apex() {
        let root = make_validation_workspace();
        let index = WorkspaceIndex::new();
        index.discover_and_index(&root).expect("index");

        let base = root.join("force-app/main/default");
        let js_diags = semantic_diagnostics(
            &base.join("lwc/parentView/parentView.js"),
            SourceKind::LwcJs,
            &index,
        );
        let js_msgs: Vec<&str> = js_diags.iter().map(|d| d.message.as_str()).collect();
        assert!(
            js_msgs.iter().any(|m| m.contains("cacheable=true")),
            "expected cacheable=true error, got {js_msgs:?}"
        );
        assert!(
            js_msgs.iter().any(|m| m.contains("wrongParam")),
            "expected wrongParam warning, got {js_msgs:?}"
        );
        assert!(
            js_msgs.iter().any(|m| m.contains("$missingProp")),
            "expected $missingProp warning, got {js_msgs:?}"
        );

        let html_diags = semantic_diagnostics(
            &base.join("lwc/parentView/parentView.html"),
            SourceKind::LwcHtml,
            &index,
        );
        let html_msgs: Vec<&str> = html_diags.iter().map(|d| d.message.as_str()).collect();
        assert!(
            html_msgs
                .iter()
                .any(|m| m.contains("Deprecated directive `if:true`"))
        );
        assert!(html_msgs.iter().any(|m| m.contains("undefinedFlag")));
        assert!(html_msgs.iter().any(|m| m.contains("unknown-prop")));
        assert!(html_msgs.iter().any(|m| m.contains("<c-does-not-exist>")));

        let _ = fs::remove_dir_all(&root);
    }
}
