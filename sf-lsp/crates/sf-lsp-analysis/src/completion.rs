use std::path::Path;

use ropey::Rope;
use sf_lsp_index::symbols::{LwcMemberKind, SalesforceImportKind, Visibility};
use sf_lsp_index::{CiName, WorkspaceIndex, to_camel_case, to_kebab_case};
use sf_lsp_parser::SourceKind;
use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, Hover, HoverContents, MarkupContent, MarkupKind,
    ParameterInformation, ParameterLabel, Position, SignatureHelp, SignatureInformation,
};

fn line_prefix(rope: &Rope, pos: Position) -> String {
    let line_idx = pos.line as usize;
    if line_idx >= rope.len_lines() {
        return String::new();
    }
    let line = rope.line(line_idx).to_string();
    let char_idx = (pos.character as usize).min(line.chars().count());
    line.chars().take(char_idx).collect()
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
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if idx >= chars.len() || !is_ident(chars[idx]) {
        if idx > 0 && is_ident(chars[idx - 1]) {
            idx -= 1;
        } else {
            return None;
        }
    }
    let mut start = idx;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx;
    while end < chars.len() && is_ident(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

/// Context-aware completions for Apex, inline SOQL, LWC HTML, and LWC JS/TS.
#[must_use]
pub fn complete(
    path: &Path,
    pos: Position,
    kind: SourceKind,
    rope: &Rope,
    index: &WorkspaceIndex,
) -> Vec<CompletionItem> {
    let prefix = line_prefix(rope, pos);
    let file_id = index.files_by_path.get(path).map(|r| *r);

    match kind {
        SourceKind::LwcHtml => complete_lwc_html(&prefix, file_id, index),
        SourceKind::LwcJs | SourceKind::LwcTs => complete_lwc_js(&prefix, file_id, index),
        SourceKind::Apex | SourceKind::ApexTrigger | SourceKind::Soql => {
            let full_line = rope
                .get_line(pos.line as usize)
                .map(|l| l.to_string())
                .unwrap_or_default();
            complete_apex_or_soql(&prefix, &full_line, file_id, index)
        }
        _ => Vec::new(),
    }
}

fn complete_lwc_html(
    prefix: &str,
    file_id: Option<sf_lsp_index::FileId>,
    index: &WorkspaceIndex,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 1. Inside `{...}` expression binding
    if let Some(open_brace) = prefix.rfind('{')
        && !prefix[open_brace..].contains('}')
    {
        if let Some(fid) = file_id
            && let Some(bundle_name) = index.file_to_bundle.get(&fid)
            && let Some(bundle) = index.lwc_bundles.get(bundle_name.value())
        {
            for m in &bundle.members {
                let kind = match m.kind {
                    LwcMemberKind::Property | LwcMemberKind::Getter => CompletionItemKind::PROPERTY,
                    LwcMemberKind::Method => CompletionItemKind::METHOD,
                };
                items.push(CompletionItem {
                    label: m.name.clone(),
                    kind: Some(kind),
                    detail: Some(if m.is_api { "@api" } else { "controller" }.to_string()),
                    ..CompletionItem::default()
                });
            }
        }
        return items;
    }

    // 2. Tag name completion after `<c-` or `<`
    if let Some(lt) = prefix.rfind('<')
        && !prefix[lt..].contains('>')
    {
        let inside_tag = &prefix[lt + 1..];
        if !inside_tag.contains(' ') {
            for bundle in index.lwc_bundles.iter() {
                items.push(CompletionItem {
                    label: bundle.tag_name.clone(),
                    kind: Some(CompletionItemKind::CLASS),
                    detail: Some(format!("LWC bundle `{}`", bundle.name)),
                    ..CompletionItem::default()
                });
            }
            return items;
        }

        // 3. Attribute completion inside `<c-child ...`
        if let Some(tag_name) = inside_tag.split_whitespace().next()
            && let Some(kebab) = tag_name.strip_prefix("c-")
        {
            let camel = to_camel_case(kebab);
            if let Some(child) = index.lwc_bundles.get(&camel) {
                for m in &child.members {
                    if m.is_api {
                        items.push(CompletionItem {
                            label: to_kebab_case(&m.name),
                            kind: Some(CompletionItemKind::PROPERTY),
                            detail: Some(format!("@api {}", m.name)),
                            ..CompletionItem::default()
                        });
                    }
                }
            }
        }

        for dir in [
            "lwc:if",
            "lwc:elseif",
            "lwc:else",
            "lwc:ref",
            "lwc:spread",
            "for:each",
            "for:item",
            "for:index",
            "key",
        ] {
            items.push(CompletionItem {
                label: dir.to_string(),
                kind: Some(CompletionItemKind::KEYWORD),
                detail: Some("LWC template directive".to_string()),
                ..CompletionItem::default()
            });
        }
    }

    items
}

fn complete_lwc_js(
    prefix: &str,
    file_id: Option<sf_lsp_index::FileId>,
    index: &WorkspaceIndex,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();

    if let Some(after_apex) = prefix.rsplit("@salesforce/apex/").next()
        && prefix.contains("@salesforce/apex/")
    {
        if let Some((cls_part, _)) = after_apex.split_once('.') {
            if let Some(cls) = index.apex_classes.get(&CiName::new(cls_part)) {
                for m in &cls.methods {
                    if m.is_aura_enabled {
                        items.push(CompletionItem {
                            label: m.name.clone(),
                            kind: Some(CompletionItemKind::METHOD),
                            detail: Some(format!(
                                "@AuraEnabled{} {}({})",
                                if m.is_cacheable { "(cacheable=true)" } else { "" },
                                m.return_type,
                                format_params(&m.params)
                            )),
                            ..CompletionItem::default()
                        });
                    }
                }
            }
        } else {
            for cls in index.apex_classes.iter() {
                for m in &cls.methods {
                    if m.is_aura_enabled {
                        items.push(CompletionItem {
                            label: format!("{}.{}", cls.name, m.name),
                            kind: Some(CompletionItemKind::METHOD),
                            detail: Some(m.return_type.clone()),
                            ..CompletionItem::default()
                        });
                    }
                }
            }
        }
        return items;
    }

    if let Some(after_schema) = prefix.rsplit("@salesforce/schema/").next()
        && prefix.contains("@salesforce/schema/")
    {
        if let Some((obj_part, _)) = after_schema.split_once('.') {
            if let Some(obj) = index.sobjects.get(&CiName::new(obj_part)) {
                for field in obj.fields.iter() {
                    items.push(CompletionItem {
                        label: field.api_name.clone(),
                        kind: Some(CompletionItemKind::FIELD),
                        detail: field.field_type.clone(),
                        ..CompletionItem::default()
                    });
                }
            }
        } else {
            for obj in index.sobjects.iter() {
                items.push(CompletionItem {
                    label: obj.api_name.clone(),
                    kind: Some(CompletionItemKind::STRUCT),
                    detail: obj.label.clone(),
                    ..CompletionItem::default()
                });
            }
        }
        return items;
    }

    if prefix.trim_end().ends_with("this.")
        && let Some(fid) = file_id
        && let Some(bundle_name) = index.file_to_bundle.get(&fid)
        && let Some(bundle) = index.lwc_bundles.get(bundle_name.value())
    {
        for m in &bundle.members {
            items.push(CompletionItem {
                label: m.name.clone(),
                kind: Some(match m.kind {
                    LwcMemberKind::Method => CompletionItemKind::METHOD,
                    _ => CompletionItemKind::PROPERTY,
                }),
                ..CompletionItem::default()
            });
        }
    }

    items
}

fn complete_apex_or_soql(
    prefix: &str,
    full_line: &str,
    file_id: Option<sf_lsp_index::FileId>,
    index: &WorkspaceIndex,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();
    let upper = prefix.to_ascii_uppercase();
    let full_upper = full_line.to_ascii_uppercase();

    // 1. Inline SOQL context (`[SELECT ... FROM ...`)
    if upper.contains("[SELECT") || upper.starts_with("SELECT ") {
        if upper.trim_end().ends_with("FROM") || (upper.contains("FROM ") && !upper.contains("WHERE")) {
            for obj in index.sobjects.iter() {
                items.push(CompletionItem {
                    label: obj.api_name.clone(),
                    kind: Some(CompletionItemKind::STRUCT),
                    detail: obj.label.clone(),
                    ..CompletionItem::default()
                });
            }
            if !items.is_empty() {
                return items;
            }
        }
        // If `FROM <SObject>` is on the line (before or after cursor), suggest its fields
        if let Some(after_from) = full_upper.split("FROM ").nth(1)
            && let Some(obj_token) = after_from
                .split(|c: char| c.is_whitespace() || c == ']')
                .find(|s| !s.is_empty())
            && let Some(obj) = index.sobjects.get(&CiName::new(obj_token))
        {
            for field in obj.fields.iter() {
                items.push(CompletionItem {
                    label: field.api_name.clone(),
                    kind: Some(CompletionItemKind::FIELD),
                    detail: field.field_type.clone(),
                    ..CompletionItem::default()
                });
            }
            return items;
        }
    }

    // 2. Dot completion: `ClassName.` or `this.`
    if let Some(dot_idx) = prefix.rfind('.') {
        let receiver: String = prefix[..dot_idx]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();

        if receiver.eq_ignore_ascii_case("this") {
            if let Some(fid) = file_id {
                for cls in index.apex_classes.iter() {
                    if cls.file == fid {
                        push_apex_members(&cls, &mut items);
                    }
                }
            }
            return items;
        }

        if !receiver.is_empty()
            && let Some(cls) = index.apex_classes.get(&CiName::new(&receiver))
        {
            push_apex_members(&cls, &mut items);
            return items;
        }
    }

    // 3. Top-level Apex classes and SObjects
    for cls in index.apex_classes.iter() {
        items.push(CompletionItem {
            label: cls.name.clone(),
            kind: Some(CompletionItemKind::CLASS),
            detail: Some("Apex Class".to_string()),
            ..CompletionItem::default()
        });
    }
    for obj in index.sobjects.iter() {
        items.push(CompletionItem {
            label: obj.api_name.clone(),
            kind: Some(CompletionItemKind::STRUCT),
            detail: Some("SObject".to_string()),
            ..CompletionItem::default()
        });
    }

    items
}

fn push_apex_members(cls: &sf_lsp_index::symbols::ApexClassSymbol, items: &mut Vec<CompletionItem>) {
    for m in &cls.methods {
        items.push(CompletionItem {
            label: m.name.clone(),
            kind: Some(CompletionItemKind::METHOD),
            detail: Some(format!(
                "{}({}) -> {}",
                m.name,
                format_params(&m.params),
                m.return_type
            )),
            ..CompletionItem::default()
        });
    }
    for f in &cls.fields {
        items.push(CompletionItem {
            label: f.name.clone(),
            kind: Some(CompletionItemKind::FIELD),
            detail: Some(f.type_name.clone()),
            ..CompletionItem::default()
        });
    }
}

/// Hover documentation for Apex, LWC, and SObject symbols.
#[must_use]
pub fn hover(
    path: &Path,
    pos: Position,
    kind: SourceKind,
    rope: &Rope,
    index: &WorkspaceIndex,
) -> Option<Hover> {
    let word = word_at_position(rope, pos)?;
    let file_id = index.files_by_path.get(path).map(|r| *r);

    let markdown = match kind {
        SourceKind::Apex | SourceKind::ApexTrigger => {
            let ci = CiName::new(&word);
            if let Some(cls) = index.apex_classes.get(&ci) {
                format!(
                    "```apex\n{} class {}\n```",
                    visibility_str(cls.visibility),
                    cls.name
                )
            } else if let Some(obj) = index.sobjects.get(&ci) {
                format!("**SObject** `{}`", obj.api_name)
            } else {
                let mut found = None;
                if let Some(fid) = file_id {
                    for cls in index.apex_classes.iter() {
                        if cls.file == fid
                            && let Some(m) = cls.methods.iter().find(|m| m.ci_name == ci)
                        {
                            found = Some(format_apex_method_hover(&cls.name, m));
                            break;
                        }
                    }
                }
                found?
            }
        }
        SourceKind::LwcHtml => {
            if let Some(kebab) = word.strip_prefix("c-") {
                let camel = to_camel_case(kebab);
                let bundle = index.lwc_bundles.get(&camel)?;
                let api_list: Vec<String> = bundle
                    .members
                    .iter()
                    .filter(|m| m.is_api)
                    .map(|m| format!("- `@api {}`", m.name))
                    .collect();
                format!(
                    "**LWC Component** `<{}>`\n\n{}",
                    bundle.tag_name,
                    if api_list.is_empty() {
                        "_No `@api` members_".to_string()
                    } else {
                        api_list.join("\n")
                    }
                )
            } else {
                let fid = file_id?;
                let bundle_name = index.file_to_bundle.get(&fid)?;
                let bundle = index.lwc_bundles.get(bundle_name.value())?;
                let member = bundle.members.iter().find(|m| m.name == word)?;
                format!(
                    "**{}.{}`** ({:?}{})",
                    bundle.name,
                    member.name,
                    member.kind,
                    if member.is_api { ", `@api`" } else { "" }
                )
            }
        }
        SourceKind::LwcJs | SourceKind::LwcTs => {
            let fid = file_id?;
            let bundle_name = index.file_to_bundle.get(&fid)?;
            let bundle = index.lwc_bundles.get(bundle_name.value())?;
            if let Some(imp) = bundle.salesforce_imports.iter().find(|i| i.local_name == word)
                && let SalesforceImportKind::Apex {
                    class_name,
                    method_name,
                } = &imp.kind
                && let Some(cls) = index.apex_classes.get(class_name)
                && let Some(m) = cls.methods.iter().find(|m| &m.ci_name == method_name)
            {
                format_apex_method_hover(&cls.name, m)
            } else {
                let member = bundle.members.iter().find(|m| m.name == word)?;
                format!(
                    "**`{}`** ({:?}{})",
                    member.name,
                    member.kind,
                    if member.is_api { ", `@api`" } else { "" }
                )
            }
        }
        _ => return None,
    };

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: markdown,
        }),
        range: None,
    })
}

/// Signature help for Apex method calls and `@wire(apexMethod, { ... })`.
#[must_use]
pub fn signature_help(
    path: &Path,
    pos: Position,
    kind: SourceKind,
    rope: &Rope,
    index: &WorkspaceIndex,
) -> Option<SignatureHelp> {
    let prefix = line_prefix(rope, pos);
    let open_paren = prefix.rfind('(')?;
    let before_paren = prefix[..open_paren].trim_end();
    let active_param = prefix[open_paren + 1..].matches(',').count() as u32;

    let ident: String = before_paren
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if ident.is_empty() {
        return None;
    }

    let method_match = match kind {
        SourceKind::Apex | SourceKind::ApexTrigger => {
            let file_id = index.files_by_path.get(path).map(|r| *r)?;
            let ci = CiName::new(&ident);
            let mut found = None;
            for cls in index.apex_classes.iter() {
                if cls.file == file_id
                    && let Some(m) = cls.methods.iter().find(|m| m.ci_name == ci)
                {
                    found = Some((cls.name.clone(), m.clone()));
                    break;
                }
            }
            found
        }
        SourceKind::LwcJs | SourceKind::LwcTs => {
            // Handle `@wire(apexMethod, ...)` or `apexMethod(...)`
            let target_ident = if ident == "wire" {
                prefix[open_paren + 1..]
                    .split(',')
                    .next()
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string()
            } else {
                ident
            };
            let file_id = index.files_by_path.get(path).map(|r| *r)?;
            let bundle_name = index.file_to_bundle.get(&file_id)?;
            let bundle = index.lwc_bundles.get(bundle_name.value())?;
            let imp = bundle
                .salesforce_imports
                .iter()
                .find(|i| i.local_name == target_ident)?;
            if let SalesforceImportKind::Apex {
                class_name,
                method_name,
            } = &imp.kind
            {
                let cls = index.apex_classes.get(class_name)?;
                let m = cls.methods.iter().find(|m| &m.ci_name == method_name)?;
                Some((cls.name.clone(), m.clone()))
            } else {
                None
            }
        }
        _ => None,
    }?;

    let (cls_name, method) = method_match;
    let label = format!(
        "{}.{}({}) -> {}",
        cls_name,
        method.name,
        format_params(&method.params),
        method.return_type
    );
    let parameters: Vec<ParameterInformation> = method
        .params
        .iter()
        .map(|p| ParameterInformation {
            label: ParameterLabel::Simple(format!("{} {}", p.type_name, p.name)),
            documentation: None,
        })
        .collect();

    Some(SignatureHelp {
        signatures: vec![SignatureInformation {
            label,
            documentation: method.is_aura_enabled.then(|| {
                Documentation::String(if method.is_cacheable {
                    "@AuraEnabled(cacheable=true)".to_string()
                } else {
                    "@AuraEnabled".to_string()
                })
            }),
            parameters: Some(parameters),
            active_parameter: Some(active_param),
        }],
        active_signature: Some(0),
        active_parameter: Some(active_param),
    })
}

fn format_params(params: &[sf_lsp_index::symbols::ApexMethodParam]) -> String {
    params
        .iter()
        .map(|p| format!("{} {}", p.type_name, p.name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn visibility_str(v: Visibility) -> &'static str {
    match v {
        Visibility::Public => "public",
        Visibility::Global => "global",
        Visibility::Protected => "protected",
        Visibility::Private => "private",
    }
}

fn format_apex_method_hover(class_name: &str, m: &sf_lsp_index::symbols::ApexMethodSymbol) -> String {
    let aura = if m.is_aura_enabled {
        if m.is_cacheable {
            "@AuraEnabled(cacheable=true)\n"
        } else {
            "@AuraEnabled\n"
        }
    } else {
        ""
    };
    format!(
        "```apex\n{}{} {}{} {}.{}({})\n```",
        aura,
        visibility_str(m.visibility),
        if m.is_static { "static " } else { "" },
        m.return_type,
        class_name,
        m.name,
        format_params(&m.params)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_completion_workspace() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("sf_lsp_comp_test_{nanos}"));
        let base = root.join("force-app/main/default");
        fs::create_dir_all(base.join("classes")).expect("classes");
        fs::create_dir_all(base.join("lwc/accountCard")).expect("lwc");
        fs::create_dir_all(base.join("objects/Account/fields")).expect("objects");

        fs::write(
            root.join("sfdx-project.json"),
            r#"{"packageDirectories":[{"path":"force-app","default":true}]}"#,
        )
        .expect("sfdx");
        fs::write(
            base.join("classes/AccountService.cls"),
            r#"public class AccountService {
    @AuraEnabled(cacheable=true)
    public static List<Account> findByName(String searchKey) { return null; }
}"#,
        )
        .expect("cls");
        fs::write(
            base.join("lwc/accountCard/accountCard.js"),
            r#"import { LightningElement, api } from 'lwc';
import findByName from '@salesforce/apex/AccountService.findByName';
export default class AccountCard extends LightningElement {
    @api recordId;
}"#,
        )
        .expect("js");
        fs::write(
            base.join("lwc/accountCard/accountCard.html"),
            "<template></template>",
        )
        .expect("html");
        fs::write(
            base.join("objects/Account/fields/Industry.field-meta.xml"),
            "<CustomField><fullName>Industry</fullName><type>Picklist</type></CustomField>",
        )
        .expect("field");
        root
    }

    #[test]
    fn provides_context_aware_completions_hover_and_signature_help() {
        let root = make_completion_workspace();
        let index = WorkspaceIndex::new();
        index.discover_and_index(&root).expect("index");
        let base = root.join("force-app/main/default");

        // 1. LWC HTML `<c-` completion
        let html_path = base.join("lwc/accountCard/accountCard.html");
        let html_rope = Rope::from_str("<template><c-</template>");
        let html_items = complete(
            &html_path,
            Position::new(0, 13),
            SourceKind::LwcHtml,
            &html_rope,
            &index,
        );
        assert!(html_items.iter().any(|i| i.label == "c-account-card"));

        // 2. Apex dot completion
        let cls_path = base.join("classes/AccountService.cls");
        let cls_rope = Rope::from_str("AccountService.");
        let apex_items = complete(
            &cls_path,
            Position::new(0, 15),
            SourceKind::Apex,
            &cls_rope,
            &index,
        );
        assert!(apex_items.iter().any(|i| i.label == "findByName"));

        // 3. Inline SOQL field completion
        let soql_rope = Rope::from_str("[SELECT  FROM Account]");
        let soql_items = complete(
            &cls_path,
            Position::new(0, 8),
            SourceKind::Apex,
            &soql_rope,
            &index,
        );
        assert!(soql_items.iter().any(|i| i.label == "Industry"));

        // 4. Hover & signature help on imported Apex method in JS
        let js_path = base.join("lwc/accountCard/accountCard.js");
        let js_rope = Rope::from_str(&fs::read_to_string(&js_path).expect("read js"));
        let h = hover(
            &js_path,
            Position::new(1, 10),
            SourceKind::LwcJs,
            &js_rope,
            &index,
        )
        .expect("hover on findByName");
        let HoverContents::Markup(m) = h.contents else {
            panic!("expected markdown hover");
        };
        assert!(m.value.contains("@AuraEnabled(cacheable=true)"));

        let sig_rope = Rope::from_str("findByName(");
        let sig = signature_help(
            &js_path,
            Position::new(0, 11),
            SourceKind::LwcJs,
            &sig_rope,
            &index,
        )
        .expect("signature help");
        assert!(sig.signatures[0].label.contains("String searchKey"));

        let _ = fs::remove_dir_all(&root);
    }
}
