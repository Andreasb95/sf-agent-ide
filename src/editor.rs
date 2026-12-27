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

pub struct RopeBuffer {
    pub rope: Rope,
    pub text_cache: String,
    pub line_ending: LineEnding,
    pub undo_stack: Vec<String>,
    pub redo_stack: Vec<String>,
    pub breakpoints: HashSet<usize>,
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
            breakpoints: HashSet::new(),
            git_gutter: HashMap::new(),
        }
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn apply_edit(&mut self, prev_text: String) {
        self.undo_stack.push(prev_text);
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.rope = Rope::from_str(&self.text_cache);
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.text_cache.clone());
            self.text_cache = prev;
            self.rope = Rope::from_str(&self.text_cache);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.text_cache.clone());
            self.text_cache = next;
            self.rope = Rope::from_str(&self.text_cache);
            true
        } else {
            false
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
            _ => {}
        }
    }
    symbols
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
    }
}
