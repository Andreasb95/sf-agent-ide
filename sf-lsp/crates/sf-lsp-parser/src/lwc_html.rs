use tree_sitter::{Node, Tree};

use crate::apex::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlAttributeRef {
    pub name: String,
    pub value: Option<String>,
    pub name_span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlCustomTagRef {
    pub tag_name: String, // e.g., "c-my-child"
    pub span: Span,
    pub attributes: Vec<HtmlAttributeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlExprRef {
    pub identifier: String,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedLwcHtml {
    pub custom_tags: Vec<HtmlCustomTagRef>,
    pub expressions: Vec<HtmlExprRef>,
    pub directives: Vec<HtmlAttributeRef>,
}

/// Extracts `<c-*>` custom component tags, attributes, and `{expr}` bindings from LWC HTML.
#[must_use]
pub fn extract_lwc_html_refs(tree: &Tree, source: &str) -> ParsedLwcHtml {
    let mut out = ParsedLwcHtml::default();
    let src = source.as_bytes();
    walk_html(tree.root_node(), src, source, &mut out);
    out
}

fn walk_html(node: Node<'_>, src: &[u8], full_source: &str, out: &mut ParsedLwcHtml) {
    match node.kind() {
        "element" => {
            if let Some(start_tag) = node
                .children(&mut node.walk())
                .find(|c| c.kind() == "start_tag" || c.kind() == "self_closing_tag")
                && let Some(tag_name_node) = start_tag
                    .children(&mut start_tag.walk())
                    .find(|c| c.kind() == "tag_name")
            {
                let tag_name = node_text(tag_name_node, src);
                let mut attributes = Vec::new();
                let mut tc = start_tag.walk();
                for attr in start_tag.children(&mut tc) {
                    if attr.kind() == "attribute"
                        && let Some(attr_name_node) = attr
                            .children(&mut attr.walk())
                            .find(|c| c.kind() == "attribute_name")
                    {
                        let attr_name = node_text(attr_name_node, src);
                        let attr_val_node = attr
                            .children(&mut attr.walk())
                            .find(|c| c.kind() == "attribute_value" || c.kind() == "quoted_attribute_value");
                        let val_text = attr_val_node.map(|n| node_text(n, src));

                        if let Some(val_node) = attr_val_node {
                            extract_braced_expressions_in_range(
                                full_source,
                                val_node.start_byte(),
                                val_node.end_byte(),
                                val_node.start_position().row as u32,
                                val_node.start_position().column as u32,
                                out,
                            );
                        }

                        let attr_ref = HtmlAttributeRef {
                            name: attr_name.clone(),
                            value: val_text,
                            name_span: Span::from_node(attr_name_node),
                        };
                        if attr_name.starts_with("if:")
                            || attr_name.starts_with("lwc:")
                            || attr_name.starts_with("for:")
                        {
                            out.directives.push(attr_ref.clone());
                        }
                        attributes.push(attr_ref);
                    }
                }
                if tag_name.starts_with("c-") {
                    out.custom_tags.push(HtmlCustomTagRef {
                        tag_name,
                        span: Span::from_node(tag_name_node),
                        attributes,
                    });
                }
            }
        }
        "text" => {
            extract_braced_expressions_in_range(
                full_source,
                node.start_byte(),
                node.end_byte(),
                node.start_position().row as u32,
                node.start_position().column as u32,
                out,
            );
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_html(child, src, full_source, out);
    }
}

fn extract_braced_expressions_in_range(
    full_source: &str,
    start_byte: usize,
    end_byte: usize,
    start_row: u32,
    start_col: u32,
    out: &mut ParsedLwcHtml,
) {
    let Some(slice) = full_source.get(start_byte..end_byte) else {
        return;
    };
    let mut line = start_row;
    let mut col = start_col;
    let mut idx = 0usize;
    let bytes = slice.as_bytes();

    while idx < bytes.len() {
        if bytes[idx] == b'\n' {
            line += 1;
            col = 0;
            idx += 1;
            continue;
        }
        if bytes[idx] == b'{' {
            let expr_start_col = col + 1;
            let expr_line = line;
            if let Some(rel_end) = slice[idx + 1..].find('}') {
                let raw_expr = &slice[idx + 1..idx + 1 + rel_end];
                let trimmed = raw_expr.trim();
                let root_ident = trimmed.split('.').next().unwrap_or("").trim();
                if !root_ident.is_empty() && !raw_expr.contains('\n') {
                    let lead_ws = raw_expr.len() - raw_expr.trim_start().len();
                    let col_start = expr_start_col + lead_ws as u32;
                    let col_end = col_start + root_ident.len() as u32;
                    out.expressions.push(HtmlExprRef {
                        identifier: root_ident.to_string(),
                        span: Span {
                            start_line: expr_line,
                            start_col: col_start,
                            end_line: expr_line,
                            end_col: col_end,
                        },
                    });
                }
                col += (rel_end + 2) as u32;
                idx += rel_end + 2;
                continue;
            }
        }
        col += 1;
        idx += 1;
    }
}

fn node_text(node: Node<'_>, src: &[u8]) -> String {
    node.utf8_text(src).unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IncrementalParser, SourceKind};

    #[test]
    fn extracts_custom_tags_and_expressions() {
        let html = r#"<template>
    <c-account-card record-id={recordId} onselect={handleSelect}></c-account-card>
    <p>{greeting}</p>
</template>"#;
        let mut parser = IncrementalParser::new(SourceKind::LwcHtml).expect("html parser");
        let tree = parser.parse_str(html, None).expect("parse html");
        let parsed = extract_lwc_html_refs(&tree, html);

        assert_eq!(parsed.custom_tags.len(), 1);
        assert_eq!(parsed.custom_tags[0].tag_name, "c-account-card");
        assert_eq!(parsed.custom_tags[0].attributes.len(), 2);

        let exprs: Vec<&str> = parsed.expressions.iter().map(|e| e.identifier.as_str()).collect();
        assert_eq!(exprs, vec!["recordId", "handleSelect", "greeting"]);
    }
}
