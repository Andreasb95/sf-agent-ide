use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tree_sitter::{Node, Tree};

use crate::apex::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParsedLwcMemberKind {
    Property,
    Getter,
    Method,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLwcMember {
    pub name: String,
    pub kind: ParsedLwcMemberKind,
    pub is_api: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedSalesforceImportKind {
    Apex {
        class_name: String,
        method_name: String,
    },
    Schema {
        object_name: String,
        field_name: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSalesforceImport {
    pub local_name: String,
    pub module_path: String,
    pub kind: ParsedSalesforceImportKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedWireUsage {
    pub target_identifier: String,
    pub param_keys: Vec<(String, Option<String>)>, // (param_key, reactive_prop e.g. Some("recordId"))
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedLwcJs {
    pub class_name: Option<String>,
    pub members: Vec<ParsedLwcMember>,
    pub salesforce_imports: Vec<ParsedSalesforceImport>,
    pub wire_usages: Vec<ParsedWireUsage>,
    pub export_fingerprint: u64,
}

/// Extracts LWC JS/TS class members (`@api` + local), `@salesforce/*` imports, and `@wire` usages.
#[must_use]
pub fn extract_lwc_js_symbols(tree: &Tree, source: &str) -> ParsedLwcJs {
    let mut out = ParsedLwcJs::default();
    let src = source.as_bytes();
    let root = tree.root_node();

    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        match child.kind() {
            "import_statement" => {
                if let Some(imp) = parse_import_statement(child, src) {
                    out.salesforce_imports.push(imp);
                }
            }
            "export_statement" => {
                let mut ec = child.walk();
                for sub in child.children(&mut ec) {
                    if sub.kind() == "class_declaration" || sub.kind() == "class" {
                        parse_lwc_class(sub, src, &mut out);
                    }
                }
            }
            "class_declaration" => {
                parse_lwc_class(child, src, &mut out);
            }
            _ => {}
        }
    }

    out.export_fingerprint = compute_lwc_fingerprint(&out.members);
    out
}

fn parse_import_statement(node: Node<'_>, src: &[u8]) -> Option<ParsedSalesforceImport> {
    let source_node = node.child_by_field_name("source")?;
    let raw_mod = node_text(source_node, src);
    let module_path = raw_mod.trim_matches(|c| c == '\'' || c == '"').to_string();

    let kind = if let Some(rest) = module_path.strip_prefix("@salesforce/apex/") {
        let (class_name, method_name) = rest.split_once('.')?;
        ParsedSalesforceImportKind::Apex {
            class_name: class_name.to_string(),
            method_name: method_name.to_string(),
        }
    } else {
        let rest = module_path.strip_prefix("@salesforce/schema/")?;
        if let Some((object_name, field_name)) = rest.split_once('.') {
            ParsedSalesforceImportKind::Schema {
                object_name: object_name.to_string(),
                field_name: Some(field_name.to_string()),
            }
        } else {
            ParsedSalesforceImportKind::Schema {
                object_name: rest.to_string(),
                field_name: None,
            }
        }
    };

    let mut local_name = String::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "import_clause" {
            local_name = node_text(child, src);
            break;
        }
    }

    Some(ParsedSalesforceImport {
        local_name,
        module_path,
        kind,
        span: Span::from_node(source_node),
    })
}

fn parse_lwc_class(node: Node<'_>, src: &[u8], out: &mut ParsedLwcJs) {
    if let Some(name_node) = node.child_by_field_name("name") {
        out.class_name = Some(node_text(name_node, src));
    }

    let Some(body) = node.child_by_field_name("body") else {
        return;
    };

    let mut pending_decorators: Vec<Node<'_>> = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        match child.kind() {
            "decorator" => {
                pending_decorators.push(child);
            }
            "field_definition" | "public_field_definition" => {
                let is_api = has_api_decorator(&pending_decorators, child, src);
                if let Some(wire) = extract_wire_decorator(&pending_decorators, child, src) {
                    out.wire_usages.push(wire);
                }
                if let Some(prop_node) = child.child_by_field_name("property") {
                    out.members.push(ParsedLwcMember {
                        name: node_text(prop_node, src),
                        kind: ParsedLwcMemberKind::Property,
                        is_api,
                        span: Span::from_node(prop_node),
                    });
                }
                pending_decorators.clear();
            }
            "method_definition" => {
                let is_api = has_api_decorator(&pending_decorators, child, src);
                if let Some(wire) = extract_wire_decorator(&pending_decorators, child, src) {
                    out.wire_usages.push(wire);
                }
                let raw_text = node_text(child, src);
                let is_getter = raw_text.starts_with("get ")
                    || child.children(&mut child.walk()).any(|c| c.kind() == "get");
                if let Some(name_node) = child.child_by_field_name("name") {
                    out.members.push(ParsedLwcMember {
                        name: node_text(name_node, src),
                        kind: if is_getter {
                            ParsedLwcMemberKind::Getter
                        } else {
                            ParsedLwcMemberKind::Method
                        },
                        is_api,
                        span: Span::from_node(name_node),
                    });
                }
                pending_decorators.clear();
            }
            _ => {
                if !child.kind().is_empty() && child.is_named() {
                    pending_decorators.clear();
                }
            }
        }
    }
}

fn has_api_decorator(pending: &[Node<'_>], member: Node<'_>, src: &[u8]) -> bool {
    let check_dec = |dec: Node<'_>| {
        let text = node_text(dec, src);
        text == "@api" || text.starts_with("@api(")
    };
    if pending.iter().copied().any(check_dec) {
        return true;
    }
    let mut cursor = member.walk();
    member
        .children(&mut cursor)
        .any(|c| c.kind() == "decorator" && check_dec(c))
}

fn extract_wire_decorator(pending: &[Node<'_>], member: Node<'_>, src: &[u8]) -> Option<ParsedWireUsage> {
    let find_wire = |dec: Node<'_>| {
        let text = node_text(dec, src);
        text.starts_with("@wire(")
    };
    let dec = pending.iter().copied().find(|&d| find_wire(d)).or_else(|| {
        let mut cursor = member.walk();
        member
            .children(&mut cursor)
            .find(|&c| c.kind() == "decorator" && find_wire(c))
    })?;

    let raw = node_text(dec, src);
    let inner = raw.strip_prefix("@wire(")?.strip_suffix(')')?;
    let mut parts = inner.splitn(2, ',');
    let target_identifier = parts.next()?.trim().to_string();

    let mut param_keys = Vec::new();
    if let Some(obj_str) = parts.next() {
        let trimmed = obj_str.trim().trim_start_matches('{').trim_end_matches('}');
        for pair in trimmed.split(',') {
            if let Some((k, v)) = pair.split_once(':') {
                let key = k.trim().to_string();
                let val = v.trim().trim_matches(|c| c == '\'' || c == '"');
                let reactive = val.strip_prefix('$').map(ToOwned::to_owned);
                if !key.is_empty() {
                    param_keys.push((key, reactive));
                }
            }
        }
    }

    Some(ParsedWireUsage {
        target_identifier,
        param_keys,
        span: Span::from_node(dec),
    })
}

fn compute_lwc_fingerprint(members: &[ParsedLwcMember]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for m in members {
        if m.is_api {
            m.name.hash(&mut hasher);
            m.kind.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn node_text(node: Node<'_>, src: &[u8]) -> String {
    node.utf8_text(src).unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IncrementalParser, SourceKind};

    #[test]
    fn extracts_lwc_api_members_imports_and_wire() {
        let js = r#"
import { LightningElement, api, wire } from 'lwc';
import getAccounts from '@salesforce/apex/AccountController.getAccounts';
import NAME_FIELD from '@salesforce/schema/Account.Name';

export default class AccountList extends LightningElement {
    @api recordId;
    searchKey = '';

    @wire(getAccounts, { searchKey: '$recordId' })
    wiredAccounts;

    @api
    refreshData() {}

    get hasRecords() {
        return true;
    }
}
"#;
        let mut parser = IncrementalParser::new(SourceKind::LwcJs).expect("js parser");
        let tree = parser.parse_str(js, None).expect("parse js");
        let parsed = extract_lwc_js_symbols(&tree, js);

        assert_eq!(parsed.class_name.as_deref(), Some("AccountList"));
        assert_eq!(parsed.salesforce_imports.len(), 2);
        assert_eq!(parsed.wire_usages.len(), 1);
        assert_eq!(parsed.wire_usages[0].target_identifier, "getAccounts");
        assert_eq!(
            parsed.wire_usages[0].param_keys,
            vec![("searchKey".to_string(), Some("recordId".to_string()))]
        );
        assert!(parsed.members.iter().any(|m| m.name == "recordId" && m.is_api));
        assert!(parsed.members.iter().any(|m| m.name == "refreshData" && m.is_api));
        assert!(
            parsed
                .members
                .iter()
                .any(|m| m.name == "hasRecords" && m.kind == ParsedLwcMemberKind::Getter)
        );
    }
}
