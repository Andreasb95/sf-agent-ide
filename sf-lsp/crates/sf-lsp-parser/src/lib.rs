pub mod apex;
pub mod lwc_html;
pub mod lwc_js;
pub mod metadata_xml;

use std::path::Path;

use ropey::Rope;
use thiserror::Error;
use tree_sitter::{InputEdit, Language, Parser, Point, Tree};

#[derive(Debug, Error)]
pub enum ParserError {
    #[error("unsupported language for Tree-sitter: {0:?}")]
    UnsupportedLanguage(SourceKind),
    #[error("failed to configure Tree-sitter language: {0}")]
    LanguageConfig(String),
    #[error("Tree-sitter returned no syntax tree")]
    ParseFailed,
    #[error("invalid LSP position ({line}, {character})")]
    InvalidPosition { line: u32, character: u32 },
    #[error("XML metadata parse error: {0}")]
    Xml(String),
}

/// Supported Salesforce & LWC file kinds in an SFDX workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    Apex,
    ApexTrigger,
    Soql,
    LwcHtml,
    LwcJs,
    LwcTs,
    LwcCss,
    ObjectMetaXml,
    FieldMetaXml,
    LwcMetaXml,
}

impl SourceKind {
    /// Detects the Salesforce source kind from a file path.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        let file_name = path.file_name()?.to_str()?;
        let lower = file_name.to_ascii_lowercase();

        if lower.ends_with(".object-meta.xml") {
            return Some(Self::ObjectMetaXml);
        }
        if lower.ends_with(".field-meta.xml") {
            return Some(Self::FieldMetaXml);
        }
        if lower.ends_with(".js-meta.xml") {
            return Some(Self::LwcMetaXml);
        }

        let is_in_lwc = path.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("lwc"))
        });

        if lower.ends_with(".cls") {
            Some(Self::Apex)
        } else if lower.ends_with(".trigger") {
            Some(Self::ApexTrigger)
        } else if lower.ends_with(".soql") {
            Some(Self::Soql)
        } else if is_in_lwc && lower.ends_with(".html") {
            Some(Self::LwcHtml)
        } else if is_in_lwc && lower.ends_with(".js") {
            Some(Self::LwcJs)
        } else if is_in_lwc && lower.ends_with(".ts") {
            Some(Self::LwcTs)
        } else if is_in_lwc && lower.ends_with(".css") {
            Some(Self::LwcCss)
        } else {
            None
        }
    }

    /// Returns the Tree-sitter language for parseable code files.
    pub fn tree_sitter_language(self) -> Option<Language> {
        match self {
            Self::Apex | Self::ApexTrigger => Some(tree_sitter_sfapex::apex::LANGUAGE.into()),
            Self::Soql => Some(tree_sitter_sfapex::soql::LANGUAGE.into()),
            Self::LwcHtml => Some(tree_sitter_html::LANGUAGE.into()),
            Self::LwcJs => Some(tree_sitter_javascript::LANGUAGE.into()),
            Self::LwcTs => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
            Self::LwcCss | Self::ObjectMetaXml | Self::FieldMetaXml | Self::LwcMetaXml => None,
        }
    }
}

/// A syntax diagnostic extracted from Tree-sitter `ERROR` or `MISSING` nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxDiagnostic {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub message: String,
    pub is_missing: bool,
}

/// Incremental Tree-sitter parser wrapper for a single `SourceKind`.
pub struct IncrementalParser {
    kind: SourceKind,
    parser: Parser,
}

impl IncrementalParser {
    pub fn new(kind: SourceKind) -> Result<Self, ParserError> {
        let language = kind
            .tree_sitter_language()
            .ok_or(ParserError::UnsupportedLanguage(kind))?;
        let mut parser = Parser::new();
        parser
            .set_language(&language)
            .map_err(|e| ParserError::LanguageConfig(e.to_string()))?;
        Ok(Self { kind, parser })
    }

    #[must_use]
    pub fn kind(&self) -> SourceKind {
        self.kind
    }

    pub fn parse_str(&mut self, source: &str, old_tree: Option<&Tree>) -> Result<Tree, ParserError> {
        self.parser
            .parse(source, old_tree)
            .ok_or(ParserError::ParseFailed)
    }

    pub fn parse_rope(&mut self, rope: &Rope, old_tree: Option<&Tree>) -> Result<Tree, ParserError> {
        self.parser
            .parse_with_options(
                &mut |byte_offset, _| {
                    if byte_offset >= rope.len_bytes() {
                        return &[][..];
                    }
                    let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
                    &chunk.as_bytes()[byte_offset - chunk_byte_idx..]
                },
                old_tree,
                None,
            )
            .ok_or(ParserError::ParseFailed)
    }
}

/// Converts an LSP UTF-16 `(line, character)` position to a byte offset and Tree-sitter `Point`.
pub fn lsp_position_to_byte_and_point(
    rope: &Rope,
    line: u32,
    character: u32,
) -> Result<(usize, Point), ParserError> {
    let line_idx = line as usize;
    if line_idx >= rope.len_lines() {
        return Err(ParserError::InvalidPosition { line, character });
    }
    let line_slice = rope.line(line_idx);
    let line_start_byte = rope.line_to_byte(line_idx);

    let mut utf16_col = 0u32;
    let mut byte_in_line = 0usize;
    for ch in line_slice.chars() {
        if utf16_col >= character || ch == '\n' || ch == '\r' {
            break;
        }
        utf16_col += ch.len_utf16() as u32;
        byte_in_line += ch.len_utf8();
    }

    Ok((line_start_byte + byte_in_line, Point::new(line_idx, byte_in_line)))
}

/// Computes a Tree-sitter `InputEdit` from an LSP incremental change before applying it to `rope`.
pub fn compute_input_edit(
    rope: &Rope,
    start_line: u32,
    start_char: u32,
    end_line: u32,
    end_char: u32,
    new_text: &str,
) -> Result<InputEdit, ParserError> {
    let (start_byte, start_position) = lsp_position_to_byte_and_point(rope, start_line, start_char)?;
    let (old_end_byte, old_end_position) = lsp_position_to_byte_and_point(rope, end_line, end_char)?;

    let new_end_byte = start_byte + new_text.len();
    let new_end_position = advance_point(start_position, new_text);

    Ok(InputEdit {
        start_byte,
        old_end_byte,
        new_end_byte,
        start_position,
        old_end_position,
        new_end_position,
    })
}

fn advance_point(start: Point, text: &str) -> Point {
    let mut row = start.row;
    let mut column = start.column;
    for byte in text.bytes() {
        if byte == b'\n' {
            row += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    Point::new(row, column)
}

/// Extracts syntax errors (`ERROR` and `MISSING` nodes) via an iterative tree walk.
#[must_use]
pub fn extract_syntax_errors(tree: &Tree, rope: &Rope) -> Vec<SyntaxDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut cursor = tree.walk();
    let mut reached_root = false;

    loop {
        let node = cursor.node();
        if node.is_error() {
            let start = node.start_position();
            let end = node.end_position();
            let snippet = node_snippet(rope, node.start_byte(), node.end_byte());
            let message = if snippet.is_empty() {
                "Syntax error".to_string()
            } else {
                format!("Syntax error near `{snippet}`")
            };
            diagnostics.push(SyntaxDiagnostic {
                start_line: start.row as u32,
                start_col: byte_col_to_utf16(rope, start.row, start.column),
                end_line: end.row as u32,
                end_col: byte_col_to_utf16(rope, end.row, end.column),
                message,
                is_missing: false,
            });
            // Skip children inside an ERROR node to avoid cascading noise.
            if !cursor.goto_next_sibling() {
                while !cursor.goto_next_sibling() {
                    if !cursor.goto_parent() {
                        reached_root = true;
                        break;
                    }
                }
            }
        } else if node.is_missing() {
            let start = node.start_position();
            let end = node.end_position();
            diagnostics.push(SyntaxDiagnostic {
                start_line: start.row as u32,
                start_col: byte_col_to_utf16(rope, start.row, start.column),
                end_line: end.row as u32,
                end_col: byte_col_to_utf16(rope, end.row, end.column),
                message: format!("Missing `{}`", node.kind()),
                is_missing: true,
            });
            if !cursor.goto_next_sibling() {
                while !cursor.goto_next_sibling() {
                    if !cursor.goto_parent() {
                        reached_root = true;
                        break;
                    }
                }
            }
        } else if node.has_error() && cursor.goto_first_child() {
            continue;
        } else if !cursor.goto_next_sibling() {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    reached_root = true;
                    break;
                }
            }
        }

        if reached_root {
            break;
        }
    }

    diagnostics
}

fn byte_col_to_utf16(rope: &Rope, row: usize, byte_col: usize) -> u32 {
    if row >= rope.len_lines() {
        return byte_col as u32;
    }
    let line = rope.line(row);
    let mut seen_bytes = 0usize;
    let mut utf16 = 0u32;
    for ch in line.chars() {
        if seen_bytes >= byte_col {
            break;
        }
        seen_bytes += ch.len_utf8();
        utf16 += ch.len_utf16() as u32;
    }
    utf16
}

fn node_snippet(rope: &Rope, start_byte: usize, end_byte: usize) -> String {
    let clamped_start = start_byte.min(rope.len_bytes());
    let clamped_end = end_byte.min(rope.len_bytes()).max(clamped_start);
    let start_char = rope.byte_to_char(clamped_start);
    let end_char = rope.byte_to_char(clamped_end).min(start_char + 24);
    rope.slice(start_char..end_char)
        .to_string()
        .trim()
        .replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_apex_and_reports_zero_errors() {
        let code = r#"
public with sharing class AccountService {
    @AuraEnabled(cacheable=true)
    public static List<Account> getAccounts(String searchKey) {
        String pattern = '%' + searchKey + '%';
        return [SELECT Id, Name FROM Account WHERE Name LIKE :pattern LIMIT 20];
    }
}
"#;
        let rope = Rope::from_str(code);
        let mut parser = IncrementalParser::new(SourceKind::Apex).expect("apex parser");
        let tree = parser.parse_rope(&rope, None).expect("parse apex");
        let errors = extract_syntax_errors(&tree, &rope);
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    }

    #[test]
    fn reports_syntax_error_for_incomplete_apex() {
        let code = "public class Broken { public void test( { } }";
        let rope = Rope::from_str(code);
        let mut parser = IncrementalParser::new(SourceKind::Apex).expect("apex parser");
        let tree = parser.parse_rope(&rope, None).expect("parse broken apex");
        let errors = extract_syntax_errors(&tree, &rope);
        assert!(!errors.is_empty());
    }

    #[test]
    fn parses_lwc_html_and_js() {
        let html = r#"<template><c-child record-id={recordId}></c-child></template>"#;
        let mut html_parser = IncrementalParser::new(SourceKind::LwcHtml).expect("html parser");
        let html_tree = html_parser.parse_str(html, None).expect("parse html");
        assert!(extract_syntax_errors(&html_tree, &Rope::from_str(html)).is_empty());

        let js = r#"import { LightningElement, api, wire } from 'lwc';
import getAccounts from '@salesforce/apex/AccountService.getAccounts';
export default class AccountList extends LightningElement {
    @api recordId;
    @wire(getAccounts, { searchKey: '$recordId' }) accounts;
}"#;
        let mut js_parser = IncrementalParser::new(SourceKind::LwcJs).expect("js parser");
        let js_tree = js_parser.parse_str(js, None).expect("parse js");
        assert!(extract_syntax_errors(&js_tree, &Rope::from_str(js)).is_empty());
    }

    #[test]
    fn detects_source_kinds() {
        assert_eq!(
            SourceKind::from_path(Path::new("force-app/main/default/classes/MyCtrl.cls")),
            Some(SourceKind::Apex)
        );
        assert_eq!(
            SourceKind::from_path(Path::new("force-app/main/default/lwc/myComp/myComp.html")),
            Some(SourceKind::LwcHtml)
        );
        assert_eq!(
            SourceKind::from_path(Path::new(
                "force-app/main/default/objects/Account/fields/Tier__c.field-meta.xml"
            )),
            Some(SourceKind::FieldMetaXml)
        );
    }
}
