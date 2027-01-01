pub mod completion;
pub mod diagnostics;
pub mod navigation;

use sf_lsp_parser::SyntaxDiagnostic;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

/// Converts Tree-sitter syntax diagnostics into LSP `Diagnostic` items.
#[must_use]
pub fn syntax_to_lsp_diagnostics(errors: &[SyntaxDiagnostic]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|err| {
            let start = Position::new(err.start_line, err.start_col);
            let mut end = Position::new(err.end_line, err.end_col);
            if end == start {
                end.character = end.character.saturating_add(1);
            }
            Diagnostic {
                range: Range::new(start, end),
                severity: Some(DiagnosticSeverity::ERROR),
                code: None,
                code_description: None,
                source: Some("sf-lsp".to_string()),
                message: err.message.clone(),
                related_information: None,
                tags: None,
                data: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_zero_width_missing_token_range() {
        let diag = SyntaxDiagnostic {
            start_line: 3,
            start_col: 12,
            end_line: 3,
            end_col: 12,
            message: "Missing `;`".to_string(),
            is_missing: true,
        };
        let lsp = syntax_to_lsp_diagnostics(&[diag]);
        assert_eq!(lsp.len(), 1);
        assert_eq!(lsp[0].range.start, Position::new(3, 12));
        assert_eq!(lsp[0].range.end, Position::new(3, 13));
        assert_eq!(lsp[0].severity, Some(DiagnosticSeverity::ERROR));
    }
}
