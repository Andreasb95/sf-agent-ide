use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tree_sitter::{Node, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParsedVisibility {
    Public,
    Global,
    Protected,
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Span {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

impl Span {
    #[must_use]
    pub fn from_node(node: Node<'_>) -> Self {
        let s = node.start_position();
        let e = node.end_position();
        Self {
            start_line: s.row as u32,
            start_col: s.column as u32,
            end_line: e.row as u32,
            end_col: e.column as u32,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParsedApexParam {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedApexMethod {
    pub name: String,
    pub visibility: ParsedVisibility,
    pub is_static: bool,
    pub is_aura_enabled: bool,
    pub is_cacheable: bool,
    pub return_type: String,
    pub params: Vec<ParsedApexParam>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedApexField {
    pub name: String,
    pub type_name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedApexClass {
    pub name: String,
    pub visibility: ParsedVisibility,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub methods: Vec<ParsedApexMethod>,
    pub fields: Vec<ParsedApexField>,
    pub span: Span,
    pub export_fingerprint: u64,
}

/// Extracts Apex class, method, field, and `@AuraEnabled` metadata from a Tree-sitter AST.
#[must_use]
pub fn extract_apex_symbols(tree: &Tree, source: &str) -> Vec<ParsedApexClass> {
    let mut classes = Vec::new();
    let root = tree.root_node();
    collect_classes(root, source.as_bytes(), &mut classes);
    classes
}

fn collect_classes(node: Node<'_>, src: &[u8], out: &mut Vec<ParsedApexClass>) {
    if node.kind() == "class_declaration" {
        if let Some(cls) = parse_class_declaration(node, src) {
            out.push(cls);
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_classes(child, src, out);
    }
}

fn parse_class_declaration(node: Node<'_>, src: &[u8]) -> Option<ParsedApexClass> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, src);
    let visibility = extract_visibility(node, src);

    let mut superclass = None;
    let mut interfaces = Vec::new();
    let mut methods = Vec::new();
    let mut fields = Vec::new();

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "superclass" => {
                let text = node_text(child, src);
                let trimmed = text.trim_start_matches("extends").trim();
                if !trimmed.is_empty() {
                    superclass = Some(trimmed.to_string());
                }
            }
            "interfaces" => {
                let mut ic = child.walk();
                for sub in child.children(&mut ic) {
                    if sub.kind() == "type_list" || sub.kind() == "type_identifier" {
                        for part in node_text(sub, src).split(',') {
                            let p = part.trim();
                            if !p.is_empty() {
                                interfaces.push(p.to_string());
                            }
                        }
                    }
                }
            }
            "class_body" => {
                let mut bc = child.walk();
                for member in child.children(&mut bc) {
                    match member.kind() {
                        "method_declaration" => {
                            if let Some(m) = parse_method_declaration(member, src) {
                                methods.push(m);
                            }
                        }
                        "field_declaration" => {
                            parse_field_declaration(member, src, &mut fields);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    let export_fingerprint = compute_class_fingerprint(&name, visibility, &methods);

    Some(ParsedApexClass {
        name,
        visibility,
        superclass,
        interfaces,
        methods,
        fields,
        span: Span::from_node(name_node),
        export_fingerprint,
    })
}

fn parse_method_declaration(node: Node<'_>, src: &[u8]) -> Option<ParsedApexMethod> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, src);
    let return_type = node
        .child_by_field_name("type")
        .map(|n| node_text(n, src))
        .unwrap_or_else(|| "void".to_string());

    let (visibility, is_static, is_aura_enabled, is_cacheable) = extract_method_modifiers(node, src);

    let mut params = Vec::new();
    if let Some(param_list) = node.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for child in param_list.children(&mut cursor) {
            if child.kind() == "formal_parameter" {
                let p_type = child
                    .child_by_field_name("type")
                    .map(|n| node_text(n, src))
                    .unwrap_or_default();
                let p_name = child
                    .child_by_field_name("name")
                    .map(|n| node_text(n, src))
                    .unwrap_or_default();
                if !p_name.is_empty() {
                    params.push(ParsedApexParam {
                        name: p_name,
                        type_name: p_type,
                    });
                }
            }
        }
    }

    Some(ParsedApexMethod {
        name,
        visibility,
        is_static,
        is_aura_enabled,
        is_cacheable,
        return_type,
        params,
        span: Span::from_node(name_node),
    })
}

fn parse_field_declaration(node: Node<'_>, src: &[u8], out: &mut Vec<ParsedApexField>) {
    let type_name = node
        .child_by_field_name("type")
        .map(|n| node_text(n, src))
        .unwrap_or_default();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "variable_declarator"
            && let Some(name_node) = child.child_by_field_name("name")
        {
            out.push(ParsedApexField {
                name: node_text(name_node, src),
                type_name: type_name.clone(),
                span: Span::from_node(name_node),
            });
        }
    }
}

fn extract_visibility(node: Node<'_>, src: &[u8]) -> ParsedVisibility {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "modifiers" {
            let text = node_text(child, src).to_ascii_lowercase();
            if text.contains("global") {
                return ParsedVisibility::Global;
            }
            if text.contains("public") {
                return ParsedVisibility::Public;
            }
            if text.contains("protected") {
                return ParsedVisibility::Protected;
            }
            if text.contains("private") {
                return ParsedVisibility::Private;
            }
        }
    }
    ParsedVisibility::Private
}

fn extract_method_modifiers(node: Node<'_>, src: &[u8]) -> (ParsedVisibility, bool, bool, bool) {
    let mut visibility = ParsedVisibility::Private;
    let mut is_static = false;
    let mut is_aura_enabled = false;
    let mut is_cacheable = false;

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "modifiers" {
            let lower = node_text(child, src).to_ascii_lowercase();
            if lower.contains("global") {
                visibility = ParsedVisibility::Global;
            } else if lower.contains("public") {
                visibility = ParsedVisibility::Public;
            } else if lower.contains("protected") {
                visibility = ParsedVisibility::Protected;
            }
            if lower.contains("static") {
                is_static = true;
            }
            if lower.contains("@auraenabled") {
                is_aura_enabled = true;
                if lower.contains("cacheable") && lower.contains("true") {
                    is_cacheable = true;
                }
            }
        }
    }

    (visibility, is_static, is_aura_enabled, is_cacheable)
}

fn compute_class_fingerprint(name: &str, visibility: ParsedVisibility, methods: &[ParsedApexMethod]) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.to_ascii_lowercase().hash(&mut hasher);
    visibility.hash(&mut hasher);
    for m in methods {
        if m.is_aura_enabled {
            m.name.to_ascii_lowercase().hash(&mut hasher);
            m.visibility.hash(&mut hasher);
            m.is_static.hash(&mut hasher);
            m.is_cacheable.hash(&mut hasher);
            m.return_type.to_ascii_lowercase().hash(&mut hasher);
            for p in &m.params {
                p.name.to_ascii_lowercase().hash(&mut hasher);
                p.type_name.to_ascii_lowercase().hash(&mut hasher);
            }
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
    fn extracts_aura_enabled_apex_methods_and_params() {
        let code = r#"
public with sharing class AccountController {
    private Integer counter = 0;

    @AuraEnabled(cacheable=true)
    public static List<Account> getAccounts(String searchKey, Integer limitSize) {
        return [SELECT Id, Name FROM Account LIMIT 10];
    }
}
"#;
        let mut parser = IncrementalParser::new(SourceKind::Apex).expect("apex parser");
        let tree = parser.parse_str(code, None).expect("parse apex");
        let classes = extract_apex_symbols(&tree, code);

        assert_eq!(classes.len(), 1);
        let cls = &classes[0];
        assert_eq!(cls.name, "AccountController");
        assert_eq!(cls.visibility, ParsedVisibility::Public);
        assert_eq!(cls.fields.len(), 1);
        assert_eq!(cls.fields[0].name, "counter");
        assert_eq!(cls.methods.len(), 1);

        let m = &cls.methods[0];
        assert_eq!(m.name, "getAccounts");
        assert!(m.is_aura_enabled);
        assert!(m.is_cacheable);
        assert!(m.is_static);
        assert_eq!(m.params.len(), 2);
        assert_eq!(m.params[0].name, "searchKey");
        assert_eq!(m.params[1].name, "limitSize");
    }
}
