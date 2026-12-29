use crate::workspace::SfFileKind;
use imara_diff::{Algorithm, diff, intern::InternedInput};
use regex::Regex;
use ropey::Rope;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn detect(text: &str) -> Self {
        if text.contains("\r\n") {
            Self::Crlf
        } else {
            Self::Lf
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GutterKind {
    Added,
    Modified,
}

#[derive(Clone, Debug)]
pub struct CodeSymbol {
    pub label: String,
    pub line: usize,
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoSnapshot {
    pub text: String,
    pub cursor_char_idx: usize,
}

pub struct RopeBuffer {
    pub rope: Rope,
    pub text_cache: String,
    pub line_ending: LineEnding,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
    pub last_edit_time: f64,
    pub last_edit_was_word_char: bool,
    pub breakpoints: HashSet<usize>,
    pub bookmarks: HashSet<usize>,
    pub git_gutter: HashMap<usize, GutterKind>,
}

impl RopeBuffer {
    pub fn from_text(text: &str) -> Self {
        let line_ending = LineEnding::detect(text);
        let normalized = text.replace("\r\n", "\n");
        let rope = Rope::from_str(&normalized);
        Self {
            rope,
            text_cache: normalized,
            line_ending,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_time: -10.0,
            last_edit_was_word_char: false,
            breakpoints: HashSet::new(),
            bookmarks: HashSet::new(),
            git_gutter: HashMap::new(),
        }
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn apply_edit(&mut self, prev_text: String) {
        self.apply_edit_with_cursor(prev_text, 0, 0.0, true);
    }

    /// Records an edit with cursor restoration and smart typing-burst coalescing.
    /// Consecutive single-character non-whitespace edits within ~0.6s are grouped into one undo step.
    pub fn apply_edit_with_cursor(
        &mut self,
        prev_text: String,
        prev_cursor: usize,
        now_secs: f64,
        force_new_step: bool,
    ) {
        if prev_text == self.text_cache {
            return;
        }
        let is_word_edit = is_single_word_char_delta(&prev_text, &self.text_cache);
        let can_coalesce = !force_new_step
            && self.last_edit_was_word_char
            && is_word_edit
            && !self.undo_stack.is_empty()
            && (now_secs - self.last_edit_time).abs() <= 0.6;

        if !can_coalesce {
            self.undo_stack.push(UndoSnapshot {
                text: prev_text,
                cursor_char_idx: prev_cursor,
            });
            if self.undo_stack.len() > 500 {
                self.undo_stack.remove(0);
            }
        }
        self.last_edit_time = now_secs;
        self.last_edit_was_word_char = !force_new_step && is_word_edit;
        self.redo_stack.clear();
        self.rope = Rope::from_str(&self.text_cache);
    }

    #[allow(dead_code)]
    pub fn undo(&mut self) -> bool {
        self.undo_with_cursor(0).is_some()
    }

    pub fn undo_with_cursor(&mut self, current_cursor: usize) -> Option<usize> {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(UndoSnapshot {
                text: self.text_cache.clone(),
                cursor_char_idx: current_cursor,
            });
            self.text_cache = prev.text;
            self.rope = Rope::from_str(&self.text_cache);
            self.last_edit_time = -10.0;
            Some(prev.cursor_char_idx.min(self.text_cache.chars().count()))
        } else {
            None
        }
    }

    #[allow(dead_code)]
    pub fn redo(&mut self) -> bool {
        self.redo_with_cursor(0).is_some()
    }

    pub fn redo_with_cursor(&mut self, current_cursor: usize) -> Option<usize> {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(UndoSnapshot {
                text: self.text_cache.clone(),
                cursor_char_idx: current_cursor,
            });
            self.text_cache = next.text;
            self.rope = Rope::from_str(&self.text_cache);
            self.last_edit_time = -10.0;
            Some(next.cursor_char_idx.min(self.text_cache.chars().count()))
        } else {
            None
        }
    }

    pub fn to_disk_string(&self) -> String {
        match self.line_ending {
            LineEnding::Lf => self.text_cache.clone(),
            LineEnding::Crlf => self.text_cache.replace('\n', "\r\n"),
        }
    }

    pub fn toggle_breakpoint(&mut self, line: usize) {
        if !self.breakpoints.remove(&line) {
            self.breakpoints.insert(line);
        }
    }

    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if self.bookmarks.remove(&line) {
            false
        } else {
            self.bookmarks.insert(line);
            true
        }
    }

    pub fn refresh_git_gutter(&mut self, workspace_root: &Path, rel_path: &str) {
        self.git_gutter.clear();
        let spec = format!("HEAD:{rel_path}");
        let Ok(out) = Command::new("git")
            .args(["show", &spec])
            .current_dir(workspace_root)
            .output()
        else {
            return;
        };
        if !out.status.success() {
            return;
        }
        let head_text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
        let input = InternedInput::new(head_text.as_str(), self.text_cache.as_str());
        let gutter = &mut self.git_gutter;
        diff(Algorithm::Histogram, &input, |before: std::ops::Range<u32>, after: std::ops::Range<u32>| {
            let kind = if before.is_empty() {
                GutterKind::Added
            } else {
                GutterKind::Modified
            };
            for line_idx in after {
                gutter.insert((line_idx as usize) + 1, kind);
            }
        });
    }
}

pub fn wal_path_for(workspace_root: &Path, rel_path: &str) -> std::path::PathBuf {
    let safe = rel_path.replace(['/', '\\', ':'], "__");
    workspace_root.join(".billes-ide").join("wal").join(format!("{safe}.wal"))
}

pub fn write_wal(workspace_root: &Path, rel_path: &str, content: &str) {
    let p = wal_path_for(workspace_root, rel_path);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(p, content);
}

pub fn load_wal(workspace_root: &Path, rel_path: &str) -> Option<String> {
    fs::read_to_string(wal_path_for(workspace_root, rel_path)).ok()
}

pub fn clear_wal(workspace_root: &Path, rel_path: &str) {
    let _ = fs::remove_file(wal_path_for(workspace_root, rel_path));
}

pub fn extract_symbols(text: &str, kind: &SfFileKind) -> Vec<CodeSymbol> {
    let mut symbols = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let line_no = idx + 1;
        match kind {
            SfFileKind::ApexClass | SfFileKind::ApexTrigger => {
                if (trimmed.contains(" class ") || trimmed.contains(" interface ")) && trimmed.contains('{') {
                    symbols.push(CodeSymbol {
                        label: trimmed.trim_end_matches('{').trim().to_string(),
                        line: line_no,
                        kind: "class",
                    });
                } else if trimmed.starts_with("trigger ") {
                    symbols.push(CodeSymbol {
                        label: trimmed.trim_end_matches('{').trim().to_string(),
                        line: line_no,
                        kind: "trigger",
                    });
                } else if (trimmed.starts_with("public ")
                    || trimmed.starts_with("private ")
                    || trimmed.starts_with("global ")
                    || trimmed.starts_with("protected "))
                    && trimmed.contains('(')
                    && trimmed.contains(')')
                {
                    let sig = trimmed.split('{').next().unwrap_or(trimmed).trim();
                    symbols.push(CodeSymbol {
                        label: sig.to_string(),
                        line: line_no,
                        kind: "method",
                    });
                }
            }
            SfFileKind::LwcComponent => {
                if trimmed.starts_with("export ") || trimmed.starts_with("async ") || trimmed.starts_with("function ") {
                    let sig = trimmed.split('{').next().unwrap_or(trimmed).trim();
                    symbols.push(CodeSymbol {
                        label: sig.to_string(),
                        line: line_no,
                        kind: "fn",
                    });
                }
            }
            SfFileKind::RustSource => {
                let core = trimmed
                    .strip_prefix("pub(crate) ")
                    .or_else(|| trimmed.strip_prefix("pub "))
                    .unwrap_or(trimmed);
                if core.starts_with("async fn ") || core.starts_with("fn ") {
                    let sig = core.split('{').next().unwrap_or(core).trim();
                    symbols.push(CodeSymbol {
                        label: sig.to_string(),
                        line: line_no,
                        kind: "fn",
                    });
                } else if core.starts_with("struct ")
                    || core.starts_with("enum ")
                    || core.starts_with("trait ")
                {
                    let kind_lbl = if core.starts_with("struct ") {
                        "struct"
                    } else if core.starts_with("enum ") {
                        "enum"
                    } else {
                        "trait"
                    };
                    let sig = core.split('{').next().unwrap_or(core).trim();
                    symbols.push(CodeSymbol {
                        label: sig.to_string(),
                        line: line_no,
                        kind: kind_lbl,
                    });
                } else if core.starts_with("impl ") || core.starts_with("mod ") {
                    let kind_lbl = if core.starts_with("impl ") { "impl" } else { "mod" };
                    let sig = core.split('{').next().unwrap_or(core).trim().trim_end_matches(';');
                    symbols.push(CodeSymbol {
                        label: sig.to_string(),
                        line: line_no,
                        kind: kind_lbl,
                    });
                }
            }
            SfFileKind::Markdown => {
                if trimmed.starts_with("# ") || trimmed.starts_with("## ") || trimmed.starts_with("### ") {
                    symbols.push(CodeSymbol {
                        label: trimmed.trim_start_matches('#').trim().to_string(),
                        line: line_no,
                        kind: "heading",
                    });
                }
            }
            SfFileKind::FlowMetadata => {
                for node in crate::workspace::parse_flow_nodes(text) {
                    symbols.push(CodeSymbol {
                        label: format!("{}: {}", node.tag, node.label),
                        line: node.line,
                        kind: "flow",
                    });
                }
                break;
            }
            _ => {}
        }
    }
    symbols
}

pub fn char_idx_to_line_col(text: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn line_to_char_idx(text: &str, target_line: usize) -> usize {
    if target_line <= 1 {
        return 0;
    }
    let mut current_line = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if ch == '\n' {
            current_line += 1;
            if current_line == target_line {
                return i + 1;
            }
        }
    }
    text.chars().count()
}

pub fn active_symbol_at_line(symbols: &[CodeSymbol], line: usize) -> Option<&CodeSymbol> {
    symbols
        .iter()
        .filter(|s| s.line <= line)
        .max_by_key(|s| s.line)
}

pub fn format_document(text: &str, rel_path: &str) -> Result<String, String> {
    let lower = rel_path.to_lowercase();
    if lower.ends_with(".json") {
        let val: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("Invalid JSON: {e}"))?;
        let mut pretty =
            serde_json::to_string_pretty(&val).map_err(|e| format!("JSON format error: {e}"))?;
        pretty.push('\n');
        return Ok(pretty);
    }

    if lower.ends_with(".xml") || lower.ends_with(".html") {
        let mut out = Vec::new();
        let mut depth: usize = 0;
        for raw in text.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                out.push(String::new());
                continue;
            }
            let is_closing = trimmed.starts_with("</");
            let is_decl_or_comment = trimmed.starts_with("<?") || trimmed.starts_with("<!--");
            let is_self_closing = trimmed.ends_with("/>")
                || (trimmed.starts_with('<') && trimmed.contains("</"));
            if is_closing {
                depth = depth.saturating_sub(1);
            }
            out.push(format!("{}{}", "  ".repeat(depth), trimmed));
            if !is_closing && !is_decl_or_comment && !is_self_closing && trimmed.starts_with('<') && trimmed.ends_with('>') {
                depth += 1;
            }
        }
        let mut result = out.join("\n");
        if text.ends_with('\n') || !result.is_empty() {
            result.push('\n');
        }
        return Ok(result);
    }

    let indent_unit = if lower.ends_with(".js")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".jsx")
        || lower.ends_with(".css")
    {
        "  "
    } else {
        "    "
    };

    let mut out = Vec::new();
    let mut depth: usize = 0;
    let mut blank_run = 0usize;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 2 {
                out.push(String::new());
            }
            continue;
        }
        blank_run = 0;
        if trimmed.starts_with('}') || trimmed.starts_with(']') || trimmed.starts_with(')') {
            depth = depth.saturating_sub(1);
        }
        out.push(format!("{}{}", indent_unit.repeat(depth), trimmed));
        if !trimmed.starts_with("//") && !trimmed.starts_with('*') {
            let opens = trimmed.chars().filter(|&c| c == '{').count();
            let closes = trimmed.chars().filter(|&c| c == '}').count();
            if opens > closes {
                depth += opens - closes;
            } else if closes > opens && !trimmed.starts_with('}') {
                depth = depth.saturating_sub(closes - opens);
            }
        }
    }
    let mut result = out.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    Ok(result)
}

pub fn apply_quick_fix_to_text(
    rel_path: &str,
    text: &str,
    diag_message: &str,
) -> Option<(String, &'static str)> {
    if diag_message.contains("missing explicit `with sharing`") {
        let mut changed = false;
        let mut lines = Vec::new();
        for line in text.lines() {
            if !changed && line.trim_start().starts_with("public class ") && !line.contains("sharing") {
                lines.push(line.replacen("public class ", "public with sharing class ", 1));
                changed = true;
            } else if !changed && line.trim_start().starts_with("global class ") && !line.contains("sharing") {
                lines.push(line.replacen("global class ", "global with sharing class ", 1));
                changed = true;
            } else {
                lines.push(line.to_string());
            }
        }
        if changed {
            let mut next = lines.join("\n");
            if text.ends_with('\n') {
                next.push('\n');
            }
            return Some((next, "Added `with sharing` to class declaration"));
        }
    }

    if diag_message.contains("Unescaped '&'") || rel_path.to_lowercase().ends_with(".xml") && diag_message.contains('&') {
        let mut out = String::with_capacity(text.len() + 16);
        let bytes = text.as_bytes();
        let mut i = 0;
        let mut changed = false;
        while i < bytes.len() {
            if bytes[i] == b'&' {
                let rest = &text[i..];
                let valid = rest.starts_with("&amp;")
                    || rest.starts_with("&lt;")
                    || rest.starts_with("&gt;")
                    || rest.starts_with("&quot;")
                    || rest.starts_with("&apos;")
                    || rest.starts_with("&#");
                if valid {
                    out.push('&');
                } else {
                    out.push_str("&amp;");
                    changed = true;
                }
                i += 1;
            } else {
                let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                out.push_str(&text[i..i + ch_len]);
                i += ch_len;
            }
        }
        if changed {
            return Some((out, "Escaped bare `&` characters as `&amp;`"));
        }
    }

    None
}

pub fn find_in_text(text: &str, query: &str, use_regex: bool, case_sensitive: bool) -> Vec<(usize, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    if use_regex {
        let pattern = if case_sensitive {
            query.to_string()
        } else {
            format!("(?i){query}")
        };
        if let Ok(re) = Regex::new(&pattern) {
            for (idx, line) in text.lines().enumerate() {
                if re.is_match(line) {
                    matches.push((idx + 1, line.trim().to_string()));
                }
            }
        }
    } else {
        let q = if case_sensitive {
            query.to_string()
        } else {
            query.to_lowercase()
        };
        for (idx, line) in text.lines().enumerate() {
            let hay = if case_sensitive {
                line.to_string()
            } else {
                line.to_lowercase()
            };
            if hay.contains(&q) {
                matches.push((idx + 1, line.trim().to_string()));
            }
        }
    }
    matches
}

pub fn replace_all_in_text(
    text: &str,
    query: &str,
    replacement: &str,
    use_regex: bool,
    case_sensitive: bool,
) -> Result<(String, usize), String> {
    if query.is_empty() {
        return Ok((text.to_string(), 0));
    }
    if use_regex {
        let pattern = if case_sensitive {
            query.to_string()
        } else {
            format!("(?i){query}")
        };
        let re = Regex::new(&pattern).map_err(|e| format!("Invalid regex: {e}"))?;
        let count = re.find_iter(text).count();
        let next = re.replace_all(text, replacement).into_owned();
        Ok((next, count))
    } else if case_sensitive {
        let count = text.matches(query).count();
        Ok((text.replace(query, replacement), count))
    } else {
        let escaped = regex::escape(query);
        let re = Regex::new(&format!("(?i){escaped}")).map_err(|e| format!("Regex error: {e}"))?;
        let count = re.find_iter(text).count();
        let next = re.replace_all(text, replacement).into_owned();
        Ok((next, count))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub detail: &'static str,
    pub insert: String,
}

/// Finds the matching bracket `(open_char_idx, close_char_idx)` for a bracket at or just before `char_idx`.
pub fn find_matching_bracket(text: &str, char_idx: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let probe = [char_idx, char_idx.saturating_sub(1)];
    for pos in probe {
        if pos >= chars.len() {
            continue;
        }
        let ch = chars[pos];
        if let Some((open, close, forward)) = match ch {
            '(' => Some(('(', ')', true)),
            '{' => Some(('{', '}', true)),
            '[' => Some(('[', ']', true)),
            ')' => Some(('(', ')', false)),
            '}' => Some(('{', '}', false)),
            ']' => Some(('[', ']', false)),
            _ => None,
        } {
            let mut depth = 0usize;
            if forward {
                for (i, &c) in chars.iter().enumerate().skip(pos) {
                    if c == open {
                        depth += 1;
                    } else if c == close {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return Some((pos, i));
                        }
                    }
                }
            } else {
                for i in (0..=pos).rev() {
                    if chars[i] == close {
                        depth += 1;
                    } else if chars[i] == open {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return Some((i, pos));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Toggles `// ` (or `<!-- ... -->` for XML/HTML) on a 1-based inclusive line range.
/// Matches VS Code behavior: if any non-empty line is uncommented, comments all non-empty lines;
/// otherwise uncomments all lines. Returns `(new_text, start_line)`.
pub fn toggle_line_comment_range(
    text: &str,
    start_line: usize,
    end_line: usize,
    rel_path: &str,
) -> (String, usize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return (text.to_string(), 1);
    }
    let last_idx = lines.len() - 1;
    let s_idx = start_line.min(end_line).saturating_sub(1).min(last_idx);
    let e_idx = start_line.max(end_line).saturating_sub(1).min(last_idx);

    let lower = rel_path.to_lowercase();
    let is_xml = lower.ends_with(".xml") || lower.ends_with(".html") || lower.ends_with(".svg");
    let is_hash = lower.ends_with(".py")
        || lower.ends_with(".yml")
        || lower.ends_with(".yaml")
        || lower.ends_with(".sh")
        || lower.ends_with(".ps1")
        || lower.ends_with(".toml");

    let all_commented = (s_idx..=e_idx).all(|idx| {
        let rest = lines[idx].trim_start();
        if rest.is_empty() {
            return true;
        }
        if is_xml {
            rest.starts_with("<!--") && rest.ends_with("-->") && rest.len() >= 7
        } else if is_hash {
            rest.starts_with('#')
        } else {
            rest.starts_with("//")
        }
    });

    for line in &mut lines[s_idx..=e_idx] {
        let lead_len = line.len() - line.trim_start().len();
        let (indent, rest) = line.split_at(lead_len);
        if rest.is_empty() && s_idx != e_idx {
            continue;
        }
        if is_xml {
            if all_commented {
                if rest.starts_with("<!--") && rest.ends_with("-->") && rest.len() >= 7 {
                    let inner = rest[4..rest.len() - 3].trim();
                    *line = format!("{indent}{inner}");
                }
            } else if !rest.is_empty() {
                *line = format!("{indent}<!-- {rest} -->");
            }
        } else if is_hash {
            if all_commented {
                if let Some(stripped) = rest.strip_prefix("# ") {
                    *line = format!("{indent}{stripped}");
                } else if let Some(stripped) = rest.strip_prefix('#') {
                    *line = format!("{indent}{stripped}");
                }
            } else {
                *line = format!("{indent}# {rest}");
            }
        } else if all_commented {
            if let Some(stripped) = rest.strip_prefix("// ") {
                *line = format!("{indent}{stripped}");
            } else if let Some(stripped) = rest.strip_prefix("//") {
                *line = format!("{indent}{stripped}");
            }
        } else {
            *line = format!("{indent}// {rest}");
        }
    }
    (lines.join("\n"), s_idx + 1)
}

/// Toggles `// ` (or `<!-- ... -->` for XML/HTML) on the given 1-based line and returns `(new_text, new_line)`.
#[allow(dead_code)]
pub fn toggle_line_comment_at(text: &str, line_no: usize, rel_path: &str) -> (String, usize) {
    toggle_line_comment_range(text, line_no, line_no, rel_path)
}

/// Duplicates the given 1-based line directly below and returns `(new_text, new_line)`.
pub fn duplicate_line_at(text: &str, line_no: usize) -> (String, usize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return (text.to_string(), 1);
    }
    let idx = line_no.saturating_sub(1).min(lines.len() - 1);
    let copy = lines[idx].clone();
    lines.insert(idx + 1, copy);
    (lines.join("\n"), idx + 2)
}

/// Deletes a 1-based inclusive line range (Ctrl+Shift+K) and returns `(new_text, new_cursor_line)`.
pub fn delete_lines_range(text: &str, start_line: usize, end_line: usize) -> (String, usize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return (String::new(), 1);
    }
    let last_idx = lines.len() - 1;
    let s_idx = start_line.min(end_line).saturating_sub(1).min(last_idx);
    let e_idx = start_line.max(end_line).saturating_sub(1).min(last_idx);
    lines.drain(s_idx..=e_idx);
    if lines.is_empty() {
        return (String::new(), 1);
    }
    let next_line = (s_idx + 1).min(lines.len());
    (lines.join("\n"), next_line)
}

/// Inserts an auto-indented blank line below `line_no` (Ctrl+Enter) and returns `(new_text, new_cursor_char_idx)`.
pub fn insert_line_below_at(text: &str, line_no: usize) -> (String, usize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return ("\n".to_string(), 1);
    }
    let idx = line_no.saturating_sub(1).min(lines.len() - 1);
    let indent = smart_indent_for_line(&lines[idx]);
    let indent_chars = indent.chars().count();
    lines.insert(idx + 1, indent);
    let joined = lines.join("\n");
    let char_idx = line_to_char_idx(&joined, idx + 2) + indent_chars;
    (joined, char_idx)
}

/// Inserts an auto-indented blank line above `line_no` (Ctrl+Shift+Enter) and returns `(new_text, new_cursor_char_idx)`.
pub fn insert_line_above_at(text: &str, line_no: usize) -> (String, usize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return ("\n".to_string(), 0);
    }
    let idx = line_no.saturating_sub(1).min(lines.len() - 1);
    let lead: String = lines[idx].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let lead_chars = lead.chars().count();
    lines.insert(idx, lead);
    let joined = lines.join("\n");
    let char_idx = line_to_char_idx(&joined, idx + 1) + lead_chars;
    (joined, char_idx)
}

/// Moves a 1-based inclusive line range up or down by one line.
pub fn move_lines_range(
    text: &str,
    start_line: usize,
    end_line: usize,
    move_up: bool,
) -> Option<(String, usize, usize)> {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return None;
    }
    let last_idx = lines.len() - 1;
    let s_idx = start_line.min(end_line).saturating_sub(1).min(last_idx);
    let e_idx = start_line.max(end_line).saturating_sub(1).min(last_idx);
    if move_up {
        if s_idx == 0 {
            return None;
        }
        let above = lines.remove(s_idx - 1);
        lines.insert(e_idx, above);
        Some((lines.join("\n"), s_idx, e_idx))
    } else {
        if e_idx >= last_idx {
            return None;
        }
        let below = lines.remove(e_idx + 1);
        lines.insert(s_idx, below);
        Some((lines.join("\n"), s_idx + 2, e_idx + 2))
    }
}

/// Moves the given 1-based line up by one line.
#[allow(dead_code)]
pub fn move_line_up_at(text: &str, line_no: usize) -> Option<(String, usize)> {
    move_lines_range(text, line_no, line_no, true).map(|(t, s, _)| (t, s))
}

/// Moves the given 1-based line down by one line.
#[allow(dead_code)]
pub fn move_line_down_at(text: &str, line_no: usize) -> Option<(String, usize)> {
    move_lines_range(text, line_no, line_no, false).map(|(t, s, _)| (t, s))
}

/// Indents or unindents a 1-based inclusive line range by 4 spaces, returning `(new_text, first_line_delta, total_delta)`.
pub fn indent_lines_range(
    text: &str,
    start_line: usize,
    end_line: usize,
    unindent: bool,
) -> (String, isize, isize) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        return (text.to_string(), 0, 0);
    }
    let last_idx = lines.len() - 1;
    let s_idx = start_line.min(end_line).saturating_sub(1).min(last_idx);
    let e_idx = start_line.max(end_line).saturating_sub(1).min(last_idx);
    let mut first_delta: isize = 0;
    let mut total_delta: isize = 0;
    for (offset, line) in lines[s_idx..=e_idx].iter_mut().enumerate() {
        let delta: isize = if unindent {
            let spaces = line.bytes().take(4).take_while(|&b| b == b' ').count();
            if spaces > 0 {
                *line = line[spaces..].to_string();
                -(spaces as isize)
            } else if line.starts_with('\t') {
                *line = line[1..].to_string();
                -1
            } else {
                0
            }
        } else {
            *line = format!("    {line}");
            4
        };
        if offset == 0 {
            first_delta = delta;
        }
        total_delta += delta;
    }
    (lines.join("\n"), first_delta, total_delta)
}

/// Computes continuous VS Code-style parent-scope indent guide levels for every line,
/// drawing guides strictly to the left of indented blocks and bridging blank lines inside blocks.
pub fn compute_continuous_indent_levels(text: &str, tab_cols: usize) -> Vec<usize> {
    const BLANK_BIT: usize = 1usize << (usize::BITS - 1);
    let tab = tab_cols.max(1);
    let mut levels = Vec::new();

    for line in text.split('\n') {
        if line.trim().is_empty() {
            levels.push(BLANK_BIT);
        } else {
            let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
            let lead_tabs = line.bytes().take_while(|&b| b == b'\t').count();
            let lvl = (lead_spaces / tab) + lead_tabs;
            levels.push(lvl.saturating_sub(1));
        }
    }

    let mut next_non_blank = 0usize;
    for lvl in levels.iter_mut().rev() {
        if *lvl & BLANK_BIT != 0 {
            *lvl = next_non_blank | BLANK_BIT;
        } else {
            next_non_blank = *lvl;
        }
    }

    let mut prev = 0usize;
    for lvl in &mut levels {
        if *lvl & BLANK_BIT != 0 {
            *lvl = prev.min(*lvl & !BLANK_BIT);
        } else {
            prev = *lvl;
        }
    }

    levels
}

/// Indents or unindents a 1-based line by 4 spaces, returning `(new_text, char_delta)`.
#[allow(dead_code)]
pub fn indent_line_at(text: &str, line_no: usize, unindent: bool) -> (String, isize) {
    let (next, first, _) = indent_lines_range(text, line_no, line_no, unindent);
    (next, first)
}

/// Applies auto-closing brackets/quotes, overtype, or backspace pair deletion after a single-character edit.
/// Returns `Some((new_text, new_cursor_char_idx))` if modified.
pub fn apply_auto_pair_edit(
    prev_text: &str,
    curr_text: &str,
    cursor_char_idx: usize,
) -> Option<(String, usize)> {
    let prev_chars: Vec<char> = prev_text.chars().collect();
    let curr_chars: Vec<char> = curr_text.chars().collect();

    // Case 1: Single character inserted at `cursor_char_idx - 1`
    if curr_chars.len() == prev_chars.len() + 1 && cursor_char_idx >= 1 && cursor_char_idx <= curr_chars.len() {
        let ins_pos = cursor_char_idx - 1;
        let ch = curr_chars[ins_pos];
        let next_ch = curr_chars.get(cursor_char_idx).copied();

        // Overtype closing bracket/quote if the exact same char is immediately ahead
        if matches!(ch, ')' | '}' | ']' | '"' | '\'' | '`') && next_ch == Some(ch) {
            // Check if it was actually a closing char (for quotes, avoid overtyping when opening)
            let is_closing_bracket = matches!(ch, ')' | '}' | ']');
            let is_quote_overtype = matches!(ch, '"' | '\'' | '`')
                && ins_pos > 0
                && !curr_chars[ins_pos - 1].is_whitespace();
            if is_closing_bracket || is_quote_overtype {
                let mut out = curr_chars;
                out.remove(cursor_char_idx);
                return Some((out.into_iter().collect(), cursor_char_idx));
            }
        }

        // Auto-close opening delimiter when next char is whitespace, EOF, or closing punctuation
        let closing = match ch {
            '(' => Some(')'),
            '{' => Some('}'),
            '[' => Some(']'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '`' => Some('`'),
            _ => None,
        };
        if let Some(close_ch) = closing {
            let allow_after = match next_ch {
                None => true,
                Some(nc) => nc.is_whitespace() || matches!(nc, ')' | '}' | ']' | ',' | ';' | ':'),
            };
            let allow_before = if matches!(ch, '"' | '\'' | '`') {
                ins_pos == 0 || !curr_chars[ins_pos - 1].is_ascii_alphanumeric()
            } else {
                true
            };
            if allow_after && allow_before {
                let mut out = curr_chars;
                out.insert(cursor_char_idx, close_ch);
                return Some((out.into_iter().collect(), cursor_char_idx));
            }
        }
    }

    // Case 2: Single character deleted (Backspace) between an empty pair like `()` -> delete closing char too
    if curr_chars.len() + 1 == prev_chars.len() && cursor_char_idx < prev_chars.len() {
        let deleted = prev_chars[cursor_char_idx];
        let expected_close = match deleted {
            '(' => Some(')'),
            '{' => Some('}'),
            '[' => Some(']'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '`' => Some('`'),
            _ => None,
        };
        if let Some(close_ch) = expected_close
            && curr_chars.get(cursor_char_idx) == Some(&close_ch) {
                let mut out = curr_chars;
                out.remove(cursor_char_idx);
                return Some((out.into_iter().collect(), cursor_char_idx));
            }
    }

    None
}

/// Computes smart Enter expansion when cursor is right after `\n`.
/// If Enter was pressed between `{}` / `[]` / `()`, expands into two lines with closing bracket indented to outer level.
/// Returns `Some((new_text, new_cursor_char_idx))`.
pub fn apply_smart_enter(text: &str, cursor_char_idx: usize) -> Option<(String, usize)> {
    if cursor_char_idx == 0 {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let nl_idx = cursor_char_idx.saturating_sub(1);
    if chars.get(nl_idx) != Some(&'\n') {
        return None;
    }
    let before: String = chars[..nl_idx].iter().collect();
    let prev_line = before.rsplit('\n').next().unwrap_or("");
    let base_indent: String = prev_line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let indent = smart_indent_for_line(prev_line);
    let next_ch = chars.get(cursor_char_idx).copied();
    let prev_trimmed = prev_line.trim_end();
    let between_pair = (prev_trimmed.ends_with('{') && next_ch == Some('}'))
        || (prev_trimmed.ends_with('[') && next_ch == Some(']'))
        || (prev_trimmed.ends_with('(') && next_ch == Some(')'));

    let byte_pos: usize = chars[..cursor_char_idx].iter().map(|c| c.len_utf8()).sum();
    if between_pair {
        let insert = format!("{indent}\n{base_indent}");
        let mut out = text.to_string();
        out.insert_str(byte_pos, &insert);
        let new_pos = cursor_char_idx + indent.chars().count();
        Some((out, new_pos))
    } else if !indent.is_empty() {
        let mut out = text.to_string();
        out.insert_str(byte_pos, &indent);
        let new_pos = cursor_char_idx + indent.chars().count();
        Some((out, new_pos))
    } else {
        None
    }
}

/// Returns the identifier `(start_byte, end_byte, word)` under `char_idx`, if any.
pub fn word_at_char_idx(text: &str, char_idx: usize) -> Option<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let is_id = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut pos = char_idx.min(chars.len());
    if pos == chars.len() || !is_id(chars[pos]) {
        if pos > 0 && is_id(chars[pos - 1]) {
            pos -= 1;
        } else {
            return None;
        }
    }
    let mut start = pos;
    while start > 0 && is_id(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < chars.len() && is_id(chars[end]) {
        end += 1;
    }
    let word: String = chars[start..end].iter().collect();
    if word.len() < 2 || word.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let start_b: usize = chars[..start].iter().map(|c| c.len_utf8()).sum();
    let end_b: usize = start_b + chars[start..end].iter().map(|c| c.len_utf8()).sum::<usize>();
    Some((start_b, end_b, word))
}

/// Finds all whole-word byte ranges `(start_byte, end_byte)` of `word` in `text`.
pub fn find_word_occurrences_bytes(text: &str, word: &str) -> Vec<(usize, usize)> {
    if word.len() < 2 {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let wlen = word.len();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = text[i..].find(word) {
        let abs = i + pos;
        let end = abs + wlen;
        let left_ok = abs == 0 || !is_id(bytes[abs - 1]);
        let right_ok = end >= bytes.len() || !is_id(bytes[end]);
        if left_ok && right_ok {
            out.push((abs, end));
            if out.len() >= 200 {
                break;
            }
        }
        i = abs + 1;
    }
    out
}

/// Finds the 1-based definition line for `word` among extracted symbols in the current file.
pub fn find_symbol_definition_line(symbols: &[CodeSymbol], word: &str) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    for sym in symbols {
        // Check if `word` appears as a whole identifier token in the symbol signature
        if !find_word_occurrences_bytes(&sym.label, word).is_empty() {
            return Some(sym.line);
        }
    }
    None
}

/// Computes smart auto-indentation when pressing Enter at `char_idx` (after `TextEdit` may or may not have inserted `\n`).
pub fn smart_indent_for_line(prev_line: &str) -> String {
    let lead: String = prev_line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let trimmed = prev_line.trim_end();
    if trimmed.ends_with('{') || trimmed.ends_with('(') || trimmed.ends_with('[') {
        format!("{lead}    ")
    } else {
        lead
    }
}

/// Returns `(prefix_start_char_idx, prefix_text)` for identifier/dot completion at `char_idx`.
pub fn word_prefix_at(text: &str, char_idx: usize) -> (usize, String) {
    let chars: Vec<char> = text.chars().collect();
    let end = char_idx.min(chars.len());
    let mut start = end;
    while start > 0 && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_' || chars[start - 1] == '.') {
        start -= 1;
    }
    let prefix: String = chars[start..end].iter().collect();
    (start, prefix)
}

/// Collects context-aware autocomplete suggestions from language keywords/snippets + file symbols + identifiers.
pub fn collect_completions(
    prefix: &str,
    rel_path: &str,
    symbols: &[CodeSymbol],
    text: &str,
) -> Vec<CompletionItem> {
    let lower_path = rel_path.to_lowercase();
    let q = prefix.to_lowercase();
    let mut out: Vec<CompletionItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_item = |label: &str, detail: &'static str, insert: &str| -> usize {
        if !q.is_empty() && !label.to_lowercase().starts_with(&q) && !label.to_lowercase().contains(&q) {
            return out.len();
        }
        if seen.insert(label.to_string()) {
            out.push(CompletionItem {
                label: label.to_string(),
                detail,
                insert: insert.to_string(),
            });
        }
        out.len()
    };

    if lower_path.ends_with(".cls") || lower_path.ends_with(".trigger") || lower_path.ends_with(".apex") {
        for (lbl, det, ins) in [
            ("sd", "snippet", "System.debug('');"),
            ("soql", "snippet", "SELECT Id, Name FROM Account WITH USER_MODE LIMIT 25"),
            ("try", "snippet", "try {\n    \n} catch (Exception e) {\n    System.debug(LoggingLevel.ERROR, e.getMessage());\n}"),
            ("istest", "snippet", "@isTest\nstatic void testMethodName() {\n    Test.startTest();\n    Test.stopTest();\n}"),
            ("forsobj", "snippet", "for (Account acc : [SELECT Id, Name FROM Account WITH USER_MODE LIMIT 50]) {\n    \n}"),
            ("System.debug", "apex", "System.debug();"),
            ("Database.query", "apex", "Database.query()"),
            ("Database.insert", "apex", "Database.insert(records, false);"),
            ("Database.update", "apex", "Database.update(records, false);"),
            ("Test.startTest", "apex", "Test.startTest();\n        Test.stopTest();"),
            ("Assert.areEqual", "apex", "Assert.areEqual(expected, actual, '');"),
            ("Assert.isTrue", "apex", "Assert.isTrue(condition, '');"),
            ("WITH USER_MODE", "soql", "WITH USER_MODE"),
            ("WITH SECURITY_ENFORCED", "soql", "WITH SECURITY_ENFORCED"),
            ("public with sharing class", "keyword", "public with sharing class "),
            ("public static void", "keyword", "public static void "),
            ("@AuraEnabled(cacheable=true)", "annotation", "@AuraEnabled(cacheable=true)"),
            ("@isTest", "annotation", "@isTest"),
            ("List<SObject>", "type", "List<SObject>"),
            ("Map<Id, SObject>", "type", "Map<Id, SObject>"),
            ("Set<Id>", "type", "Set<Id>"),
        ] {
            push_item(lbl, det, ins);
        }
    } else if lower_path.ends_with(".soql") {
        for (lbl, det, ins) in [
            ("SELECT", "soql", "SELECT Id, Name "),
            ("FROM", "soql", "FROM "),
            ("WHERE", "soql", "WHERE "),
            ("WITH USER_MODE", "soql", "WITH USER_MODE "),
            ("WITH SECURITY_ENFORCED", "soql", "WITH SECURITY_ENFORCED "),
            ("ORDER BY", "soql", "ORDER BY "),
            ("GROUP BY", "soql", "GROUP BY "),
            ("LIMIT", "soql", "LIMIT 50"),
            ("Account", "sobject", "Account"),
            ("Contact", "sobject", "Contact"),
            ("Opportunity", "sobject", "Opportunity"),
            ("Case", "sobject", "Case"),
            ("Lead", "sobject", "Lead"),
            ("User", "sobject", "User"),
        ] {
            push_item(lbl, det, ins);
        }
    } else if lower_path.ends_with(".rs") {
        for (lbl, det, ins) in [
            ("println!", "macro", "println!(\"{:?}\", );"),
            ("format!", "macro", "format!(\"{}\", )"),
            ("pub fn", "keyword", "pub fn "),
            ("pub struct", "keyword", "pub struct "),
            ("impl", "keyword", "impl "),
            ("match", "keyword", "match  {\n    _ => {},\n}"),
            ("#[derive(Clone, Debug)]", "attr", "#[derive(Clone, Debug)]"),
            ("#[test]", "attr", "#[test]"),
        ] {
            push_item(lbl, det, ins);
        }
    } else if lower_path.ends_with(".js") || lower_path.ends_with(".ts") {
        for (lbl, det, ins) in [
            ("import { LightningElement, api } from 'lwc';", "lwc", "import { LightningElement, api } from 'lwc';"),
            ("@wire", "lwc", "@wire(methodName, { param: '$recordId' })"),
            ("@track", "lwc", "@track "),
            ("console.log", "js", "console.log();"),
            ("async function", "js", "async function "),
            ("export default class", "js", "export default class "),
        ] {
            push_item(lbl, det, ins);
        }
    }

    for sym in symbols {
        let name_part = sym.label.split('(').next().unwrap_or(&sym.label).split_whitespace().last().unwrap_or(&sym.label);
        push_item(name_part, sym.kind, name_part);
    }

    // Also harvest identifiers from the current buffer (fast, capped)
    for token in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if token.len() >= 3 && token.len() <= 48 && token.as_bytes()[0].is_ascii_alphabetic()
            && push_item(token, "word", token) >= 32 {
                break;
            }
    }

    // Rank exact prefix matches ahead of substring matches, then shorter labels first
    if !q.is_empty() {
        out.sort_by_key(|item| {
            let low = item.label.to_lowercase();
            let tier = if low == q {
                0usize
            } else if low.starts_with(&q) {
                1usize
            } else {
                2usize
            };
            (tier, item.label.len())
        });
    }

    out.truncate(14);
    out
}

/// Returns `(1-based line, start_char, end_char)` for every match in `text` (used for Find Next/Prev/Replace).
pub fn find_all_match_offsets(
    text: &str,
    query: &str,
    use_regex: bool,
    case_sensitive: bool,
) -> Vec<(usize, usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let pattern = if use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let full = if case_sensitive {
        pattern
    } else {
        format!("(?i){pattern}")
    };
    let Ok(re) = Regex::new(&full) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in re.find_iter(text) {
        let start_char = text[..m.start()].chars().count();
        let end_char = start_char + text[m.start()..m.end()].chars().count();
        let (line, _) = char_idx_to_line_col(text, start_char);
        out.push((line, start_char, end_char));
        if out.len() >= 1000 {
            break;
        }
    }
    out
}

fn is_single_word_char_delta(prev: &str, next: &str) -> bool {
    let p_len = prev.chars().count();
    let n_len = next.chars().count();
    if p_len.abs_diff(n_len) != 1 {
        return false;
    }
    let mut p_it = prev.chars();
    let mut n_it = next.chars();
    while let (Some(pc), Some(nc)) = (p_it.clone().next(), n_it.clone().next()) {
        if pc == nc {
            p_it.next();
            n_it.next();
        } else {
            break;
        }
    }
    let changed_char = if n_len > p_len {
        n_it.next()
    } else {
        p_it.next()
    };
    changed_char.is_some_and(|c| !c.is_whitespace() && c != '\n' && c != '\r')
}

/// Returns up to 2 sticky-scroll header `(line_no, trimmed_signature)` pairs
/// for the enclosing class/method/block scopes above `top_visible_line` (1-indexed).
pub fn compute_sticky_scroll_headers(
    text: &str,
    symbols: &[CodeSymbol],
    top_visible_line: usize,
) -> Vec<(usize, String)> {
    if top_visible_line <= 1 {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut headers: Vec<(usize, String)> = Vec::new();

    // Find the last class/struct/enum/interface symbol above top_visible_line,
    // plus the last method/function symbol above top_visible_line.
    let mut class_sym: Option<&CodeSymbol> = None;
    let mut fn_sym: Option<&CodeSymbol> = None;
    for sym in symbols {
        if sym.line >= top_visible_line {
            break;
        }
        let kind_lower = sym.kind.to_ascii_lowercase();
        if kind_lower.contains("class")
            || kind_lower.contains("struct")
            || kind_lower.contains("interface")
            || kind_lower.contains("enum")
            || kind_lower.contains("trigger")
        {
            class_sym = Some(sym);
            fn_sym = None;
        } else if kind_lower.contains("method")
            || kind_lower.contains("fn")
            || kind_lower.contains("func")
            || kind_lower.contains("constructor")
        {
            fn_sym = Some(sym);
        }
    }

    for sym in [class_sym, fn_sym].into_iter().flatten() {
        if let Some(raw) = lines.get(sym.line.saturating_sub(1)) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                headers.push((sym.line, trimmed.to_string()));
            }
        }
    }
    headers
}

/// Structurally expands a `(start_char, end_char)` selection:
/// empty -> word -> full line -> enclosing `{ ... }` block -> entire buffer.
pub fn expand_selection_range(text: &str, start_char: usize, end_char: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let s = start_char.min(len);
    let e = end_char.min(len);
    let (lo, hi) = if s <= e { (s, e) } else { (e, s) };

    // 1. Empty selection -> word under cursor
    if lo == hi
        && let Some((ws, we, _)) = word_at_char_idx(text, lo)
        && ws < we
    {
        return (ws, we);
    }

    // 2. Within a single line -> expand to full line (excluding trailing \n)
    let line_start = chars[..lo]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    let line_end = chars[hi..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(len, |i| hi + i);
    if lo > line_start || hi < line_end {
        return (line_start, line_end);
    }

    // 3. Full line(s) -> expand to enclosing `{ ... }` block
    let mut depth = 0i32;
    let mut open_pos = None;
    for i in (0..lo).rev() {
        match chars[i] {
            '}' => depth += 1,
            '{' => {
                if depth == 0 {
                    open_pos = Some(i);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    if let Some(op) = open_pos {
        let mut d = 0i32;
        for (j, &ch) in chars.iter().enumerate().skip(op) {
            match ch {
                '{' => d += 1,
                '}' => {
                    d -= 1;
                    if d == 0 {
                        let close_end = j + 1;
                        if op < lo || close_end > hi {
                            return (op, close_end);
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    (0, len)
}

/// Finds the next occurrence of `query` after `after_char` (wrapping around),
/// returning `(start_char, end_char)`.
pub fn find_next_occurrence_char_range(
    text: &str,
    after_char: usize,
    query: &str,
) -> Option<(usize, usize)> {
    if query.is_empty() {
        return None;
    }
    let query_chars = query.chars().count();
    let after_byte = text
        .char_indices()
        .nth(after_char)
        .map_or(text.len(), |(b, _)| b);
    let found_byte = text[after_byte..]
        .find(query)
        .map(|rel| after_byte + rel)
        .or_else(|| text[..after_byte].find(query))?;
    let start_char = text[..found_byte].chars().count();
    Some((start_char, start_char + query_chars))
}

/// Splits off the next word (including leading whitespace) from a ghost suggestion
/// for `Ctrl+Right` word-by-word partial acceptance.
pub fn accept_ghost_next_word(ghost_text: &str) -> (&str, &str) {
    if ghost_text.is_empty() {
        return ("", "");
    }
    let mut seen_non_ws = false;
    let mut split_byte = ghost_text.len();
    for (idx, ch) in ghost_text.char_indices() {
        if ch.is_whitespace() {
            if seen_non_ws {
                split_byte = idx;
                break;
            }
        } else {
            seen_non_ws = true;
            if idx > 0 && !ch.is_alphanumeric() && ch != '_' {
                split_byte = idx;
                break;
            }
        }
    }
    (&ghost_text[..split_byte], &ghost_text[split_byte..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rope_buffer_undo_redo_and_line_endings() {
        let mut buf = RopeBuffer::from_text("line1\r\nline2\r\n");
        assert_eq!(buf.line_ending, LineEnding::Crlf);
        assert_eq!(buf.line_count(), 3);
        let prev = buf.text_cache.clone();
        buf.text_cache.push_str("line3");
        buf.apply_edit(prev);
        assert!(buf.to_disk_string().contains("\r\n"));
        assert!(buf.undo());
        assert!(!buf.text_cache.contains("line3"));
        assert!(buf.redo());
        assert!(buf.text_cache.contains("line3"));
    }

    #[test]
    fn extract_symbols_and_find_replace() {
        let apex = "public with sharing class LeadService {\n  public static void score(List<Lead> leads) {}\n}";
        let syms = extract_symbols(apex, &SfFileKind::ApexClass);
        assert_eq!(syms.len(), 2);
        assert_eq!(syms[0].kind, "class");
        assert_eq!(syms[1].kind, "method");

        let (replaced, count) = replace_all_in_text(apex, "Lead", "Account", false, true).unwrap();
        assert_eq!(count, 2);
        assert!(replaced.contains("AccountService"));

        let rs = "pub struct App {}\npub fn run() {}\n";
        let rs_syms = extract_symbols(rs, &SfFileKind::RustSource);
        assert_eq!(rs_syms.len(), 2);
        assert_eq!(rs_syms[0].kind, "struct");
        assert_eq!(rs_syms[1].kind, "fn");

        let md = "# Title\n## Section\nBody\n";
        let md_syms = extract_symbols(md, &SfFileKind::Markdown);
        assert_eq!(md_syms.len(), 2);
        assert_eq!(md_syms[0].label, "Title");
    }

    #[test]
    fn cursor_line_col_format_and_quick_fixes() {
        let src = "line1\nline2\nline3";
        assert_eq!(char_idx_to_line_col(src, 0), (1, 1));
        assert_eq!(char_idx_to_line_col(src, 6), (2, 1));
        assert_eq!(line_to_char_idx(src, 3), 12);

        let pretty = format_document("{\"a\":1,\"b\":2}", "test.json").unwrap();
        assert!(pretty.contains("\n  \"a\": 1"));

        let apex_raw = "public class MySvc {\nvoid go() {\nSystem.debug('ok');\n}\n}";
        let apex_fmt = format_document(apex_raw, "MySvc.cls").unwrap();
        assert!(apex_fmt.contains("    void go() {"));
        assert!(apex_fmt.contains("        System.debug('ok');"));

        let (fixed_apex, _) = apply_quick_fix_to_text(
            "MySvc.cls",
            "public class MySvc {\n}\n",
            "Apex class missing explicit `with sharing`",
        )
        .unwrap();
        assert!(fixed_apex.contains("public with sharing class MySvc"));

        let (fixed_xml, _) = apply_quick_fix_to_text(
            "A.flow-meta.xml",
            "<Flow><label>R&D & QA</label></Flow>",
            "Unescaped '&' in Salesforce XML metadata.",
        )
        .unwrap();
        assert_eq!(fixed_xml, "<Flow><label>R&amp;D &amp; QA</label></Flow>");
    }

    #[test]
    fn smart_editing_brackets_comments_and_completions() {
        let code = "if (a && (b > 0)) {\n    x = 1;\n}";
        assert_eq!(find_matching_bracket(code, 3), Some((3, 16)));
        assert_eq!(find_matching_bracket(code, 18), Some((18, 31)));

        let (commented, _) = toggle_line_comment_at("    int x = 1;", 1, "Demo.cls");
        assert_eq!(commented, "    // int x = 1;");
        let (uncommented, _) = toggle_line_comment_at(&commented, 1, "Demo.cls");
        assert_eq!(uncommented, "    int x = 1;");

        let (dup, ln) = duplicate_line_at("a\nb", 1);
        assert_eq!(dup, "a\na\nb");
        assert_eq!(ln, 2);

        let (up, uln) = move_line_up_at("a\nb\nc", 2).unwrap();
        assert_eq!(up, "b\na\nc");
        assert_eq!(uln, 1);

        let (dn, dln) = move_line_down_at("a\nb\nc", 2).unwrap();
        assert_eq!(dn, "a\nc\nb");
        assert_eq!(dln, 3);

        let (ind, delta) = indent_line_at("hello", 1, false);
        assert_eq!(ind, "    hello");
        assert_eq!(delta, 4);
        let (unind, udelta) = indent_line_at(&ind, 1, true);
        assert_eq!(unind, "hello");
        assert_eq!(udelta, -4);

        assert_eq!(smart_indent_for_line("    if (ok) {"), "        ");
        assert_eq!(word_prefix_at("  Sys", 5), (2, "Sys".to_string()));

        let comps = collect_completions("Sys", "Demo.cls", &[], "System.debug('x');");
        assert!(comps.iter().any(|c| c.label == "System.debug"));

        let matches = find_all_match_offsets("foo bar\nFOO baz", "foo", false, false);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0], (1, 0, 3));
        assert_eq!(matches[1], (2, 8, 11));
    }

    #[test]
    fn modern_ide_auto_pairs_smart_enter_and_multiline_ops() {
        // Auto-close opening paren
        let (closed, cur) = apply_auto_pair_edit("foo", "foo(", 4).unwrap();
        assert_eq!(closed, "foo()");
        assert_eq!(cur, 4);

        // Overtype closing paren
        let (over, o_cur) = apply_auto_pair_edit("foo()", "foo())", 5).unwrap();
        assert_eq!(over, "foo()");
        assert_eq!(o_cur, 5);

        // Backspace deletes empty pair
        let (del, d_cur) = apply_auto_pair_edit("foo()", "foo)", 3).unwrap();
        assert_eq!(del, "foo");
        assert_eq!(d_cur, 3);

        // Smart Enter between braces
        let (expanded, e_cur) = apply_smart_enter("    if (ok) {\n}", 14).unwrap();
        assert_eq!(expanded, "    if (ok) {\n        \n    }");
        assert_eq!(e_cur, 22);

        // Multi-line comment toggle (mixed commented/uncommented -> comments all, then uncomments all)
        let src = "    a = 1;\n    // b = 2;";
        let (all_c, _) = toggle_line_comment_range(src, 1, 2, "Demo.cls");
        assert_eq!(all_c, "    // a = 1;\n    // // b = 2;");
        let (un_c, _) = toggle_line_comment_range("    // a = 1;\n    // b = 2;", 1, 2, "Demo.cls");
        assert_eq!(un_c, "    a = 1;\n    b = 2;");

        // Multi-line indent & unindent
        let (ind, first_d, total_d) = indent_lines_range("a\nb\nc", 1, 2, false);
        assert_eq!(ind, "    a\n    b\nc");
        assert_eq!((first_d, total_d), (4, 8));
        let (unind, _, _) = indent_lines_range(&ind, 1, 2, true);
        assert_eq!(unind, "a\nb\nc");

        // Multi-line move & delete
        let (moved, s, e) = move_lines_range("1\n2\n3\n4", 2, 3, true).unwrap();
        assert_eq!(moved, "2\n3\n1\n4");
        assert_eq!((s, e), (1, 2));
        let (after_del, ln) = delete_lines_range("1\n2\n3\n4", 2, 3);
        assert_eq!(after_del, "1\n4");
        assert_eq!(ln, 2);

        // Insert line below / above
        let (below, b_cur) = insert_line_below_at("    if (x) {\n    }", 1);
        assert_eq!(below, "    if (x) {\n        \n    }");
        assert_eq!(b_cur, 21);
        let (above, a_cur) = insert_line_above_at("    let x = 1;", 1);
        assert_eq!(above, "    \n    let x = 1;");
        assert_eq!(a_cur, 4);

        // Word under cursor & whole-word occurrences
        let code = "let count = 1;\nlet counter = count + 2;";
        let (_, _, word) = word_at_char_idx(code, 5).unwrap();
        assert_eq!(word, "count");
        let occs = find_word_occurrences_bytes(code, &word);
        assert_eq!(occs.len(), 2);

        // Go to definition in file
        let syms = extract_symbols("pub struct Engine {}\npub fn start_engine() {}", &SfFileKind::RustSource);
        assert_eq!(find_symbol_definition_line(&syms, "Engine"), Some(1));
        assert_eq!(find_symbol_definition_line(&syms, "start_engine"), Some(2));

        // Continuous VS Code-style parent-scope indent levels across blank lines inside blocks
        let blk = "class A {\n    void m() {\n\n        int x = 1;\n    }\n\n}";
        assert_eq!(compute_continuous_indent_levels(blk, 4), vec![0, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn rope_buffer_coalesces_typing_bursts_and_restores_cursor() {
        let mut buf = RopeBuffer::from_text("hello");
        let p0 = buf.text_cache.clone();
        buf.text_cache.push(' ');
        buf.apply_edit_with_cursor(p0, 5, 1.0, false);

        // Burst typing "world" within 0.6s
        let mut t = 1.1;
        for (idx, ch) in "world".chars().enumerate() {
            let prev = buf.text_cache.clone();
            buf.text_cache.push(ch);
            buf.apply_edit_with_cursor(prev, 6 + idx, t, false);
            t += 0.05;
        }
        assert_eq!(buf.text_cache, "hello world");
        assert_eq!(buf.undo_stack.len(), 2); // space + coalesced "world"

        let cur = buf.undo_with_cursor(11).unwrap();
        assert_eq!(buf.text_cache, "hello ");
        assert_eq!(cur, 6);

        let cur2 = buf.redo_with_cursor(cur).unwrap();
        assert_eq!(buf.text_cache, "hello world");
        assert_eq!(cur2, 11);
    }

    #[test]
    fn finds_matching_brackets_across_lines() {
        let code = "if (a && (b > 0)) {\n    return [1, 2];\n}";
        // Cursor right after opening `{` at char index 18 -> char 18 is `{`, matches `}` at 39
        assert_eq!(find_matching_bracket(code, 19), Some((18, 39)));
        // Cursor right before `(` at char index 3 -> matches `)` at 16
        assert_eq!(find_matching_bracket(code, 3), Some((3, 16)));
        // Cursor on `[` -> matches `]`
        let open_sq = code.chars().position(|c| c == '[').unwrap();
        let close_sq = code.chars().position(|c| c == ']').unwrap();
        assert_eq!(find_matching_bracket(code, open_sq), Some((open_sq, close_sq)));
    }

    #[test]
    fn sticky_scroll_expand_selection_next_occurrence_and_partial_ghost() {
        let code = "public class Svc {\n    public void run() {\n        Integer total = 1;\n        total += 2;\n    }\n}\n";
        let syms = extract_symbols(code, &SfFileKind::ApexClass);
        let sticky = compute_sticky_scroll_headers(code, &syms, 4);
        assert_eq!(sticky.len(), 2);
        assert_eq!(sticky[0].0, 1);
        assert_eq!(sticky[1].0, 2);

        // Word -> line -> block
        let tot_idx = code.find("total").unwrap();
        let (ws, we) = expand_selection_range(code, tot_idx + 2, tot_idx + 2);
        assert_eq!(&code[ws..we], "total");
        let (ls, le) = expand_selection_range(code, ws, we);
        assert_eq!(code[ls..le].trim(), "Integer total = 1;");
        let (bs, be) = expand_selection_range(code, ls, le);
        assert!(code[bs..be].starts_with('{') && code[bs..be].ends_with('}'));

        let next = find_next_occurrence_char_range(code, we, "total").unwrap();
        assert!(next.0 > we);

        let (chunk, rest) = accept_ghost_next_word("  return total;");
        assert_eq!(chunk, "  return");
        assert_eq!(rest, " total;");
    }

    #[test]
    fn compute_continuous_indent_levels_handles_tabs_blank_runs_and_empty() {
        assert_eq!(compute_continuous_indent_levels("", 4), vec![0]);
        let nested = "fn a() {\n\t\tif x {\n\n   \n\t\t\treturn;\n\t\t}\n\n}";
        assert_eq!(compute_continuous_indent_levels(nested, 4), vec![0, 1, 1, 1, 2, 1, 0, 0]);
        // Trailing blank lines bridge to 0
        let trailing = "  a\n    b\n\n";
        assert_eq!(compute_continuous_indent_levels(trailing, 2), vec![0, 1, 0, 0]);
    }

    #[test]
    fn rope_buffer_keeps_rope_synced_with_text_cache() {
        let mut buf = RopeBuffer::from_text("alpha\r\nbeta");
        assert_eq!(buf.rope.to_string(), buf.text_cache);

        let prev = buf.rope.to_string();
        buf.text_cache.push_str("\ngamma");
        buf.apply_edit_with_cursor(prev, 10, 1.0, true);
        assert_eq!(buf.rope.to_string(), buf.text_cache);

        let cur = buf.undo_with_cursor(16).unwrap();
        assert_eq!(buf.rope.to_string(), buf.text_cache);
        let _ = buf.redo_with_cursor(cur).unwrap();
        assert_eq!(buf.rope.to_string(), buf.text_cache);
    }
}
