use crate::editor::extract_symbols;
use crate::workspace::{SfFileKind, WorkspaceFile};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct IndexedSymbol {
    pub name: String,
    pub kind: String,
    pub rel_path: String,
    pub line: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct IndexedReference {
    pub symbol_name: String,
    pub from_rel_path: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Clone, Debug, Default)]
pub struct CodeIndex {
    pub symbols: Vec<IndexedSymbol>,
    pub by_name: HashMap<String, Vec<usize>>,
    pub by_file: HashMap<String, Vec<usize>>,
    pub dependencies: HashMap<String, Vec<String>>,
    pub docs_and_specs: Vec<String>,
}

impl CodeIndex {
    pub fn build_for_workspace(root: &Path, files: &[WorkspaceFile]) -> Self {
        let mut idx = Self::default();
        for f in files.iter().take(3000) {
            let lower = f.rel_path.to_lowercase();
            if lower.ends_with(".md")
                || lower.starts_with("docs/")
                || lower.starts_with("specs/")
                || lower.contains(".harness/specs/")
            {
                idx.docs_and_specs.push(f.rel_path.clone());
            }
            idx.index_single_file(root, &f.rel_path, &f.kind);
        }
        idx.build_dependencies(files);
        idx
    }

    #[allow(dead_code)]
    pub fn update_file(&mut self, root: &Path, rel_path: &str, kind: &SfFileKind, files: &[WorkspaceFile]) {
        // Mark old entries for this file as empty by rebuilding its slice or full light re-index if needed.
        // Removing indices from Vec shifts positions, so only re-index if small or rebuild cleanly.
        if files.len() <= 1500 {
            *self = Self::build_for_workspace(root, files);
        } else {
            self.index_single_file(root, rel_path, kind);
        }
    }

    fn index_single_file(&mut self, root: &Path, rel_path: &str, kind: &SfFileKind) {
        if !matches!(
            kind,
            SfFileKind::ApexClass
                | SfFileKind::ApexTrigger
                | SfFileKind::RustSource
                | SfFileKind::LwcComponent
                | SfFileKind::Other
        ) {
            return;
        }
        let lower = rel_path.to_lowercase();
        if matches!(kind, SfFileKind::Other)
            && !lower.ends_with(".rs")
            && !lower.ends_with(".py")
            && !lower.ends_with(".go")
            && !lower.ends_with(".ts")
            && !lower.ends_with(".tsx")
            && !lower.ends_with(".js")
        {
            return;
        }
        let abs = root.join(rel_path);
        let Ok(content) = fs::read_to_string(&abs) else {
            return;
        };
        let syms = extract_symbols(&content, kind);
        for sym in syms {
            let head = sym
                .label
                .split(['(', '<', ':', '{'])
                .next()
                .unwrap_or(&sym.label)
                .trim();
            let clean_name = head
                .split_whitespace()
                .last()
                .unwrap_or(head)
                .trim()
                .to_string();
            if clean_name.len() < 2 {
                continue;
            }
            let pos = self.symbols.len();
            self.symbols.push(IndexedSymbol {
                name: clean_name.clone(),
                kind: sym.kind.to_string(),
                rel_path: rel_path.to_string(),
                line: sym.line,
            });
            self.by_name
                .entry(clean_name.to_lowercase())
                .or_default()
                .push(pos);
            self.by_file
                .entry(rel_path.to_string())
                .or_default()
                .push(pos);
        }
    }

    fn build_dependencies(&mut self, files: &[WorkspaceFile]) {
        self.dependencies.clear();
        let mut stem_map: HashMap<String, Vec<String>> = HashMap::new();
        for f in files {
            let stem = Path::new(&f.rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim_end_matches("-meta")
                .to_lowercase();
            if stem.len() >= 3 {
                stem_map.entry(stem).or_default().push(f.rel_path.clone());
            }
        }

        for f in files {
            let stem = Path::new(&f.rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim_end_matches("-meta")
                .to_lowercase();
            let mut related = HashSet::new();
            if let Some(peers) = stem_map.get(&stem) {
                for p in peers {
                    if p != &f.rel_path {
                        related.insert(p.clone());
                    }
                }
            }
            // Link Foo <-> FooTest and FooTrigger
            let test_stem = format!("{stem}test");
            if let Some(tests) = stem_map.get(&test_stem) {
                for t in tests {
                    related.insert(t.clone());
                }
            }
            let trig_stem = format!("{stem}trigger");
            if let Some(trigs) = stem_map.get(&trig_stem) {
                for t in trigs {
                    related.insert(t.clone());
                }
            }
            if !related.is_empty() {
                let mut vec: Vec<String> = related.into_iter().collect();
                vec.sort();
                self.dependencies.insert(f.rel_path.clone(), vec);
            }
        }
    }

    pub fn find_definitions(&self, symbol: &str) -> Vec<&IndexedSymbol> {
        let key = symbol.trim().to_lowercase();
        let Some(indices) = self.by_name.get(&key) else {
            return Vec::new();
        };
        indices.iter().filter_map(|&i| self.symbols.get(i)).collect()
    }

    pub fn find_references(
        &self,
        root: &Path,
        symbol: &str,
        files: &[WorkspaceFile],
        max_results: usize,
    ) -> Vec<IndexedReference> {
        let sym = symbol.trim();
        if sym.len() < 2 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for f in files {
            if out.len() >= max_results {
                break;
            }
            let abs = root.join(&f.rel_path);
            let Ok(text) = fs::read_to_string(&abs) else {
                continue;
            };
            for (idx, line) in text.lines().enumerate() {
                if line.contains(sym) {
                    out.push(IndexedReference {
                        symbol_name: sym.to_string(),
                        from_rel_path: f.rel_path.clone(),
                        line: idx + 1,
                        snippet: line.trim().chars().take(120).collect(),
                    });
                    if out.len() >= max_results {
                        break;
                    }
                }
            }
        }
        out
    }

    pub fn related_files(&self, rel_path: &str) -> Vec<String> {
        self.dependencies.get(rel_path).cloned().unwrap_or_default()
    }

    pub fn build_scored_context(
        &self,
        root: &Path,
        active_rel: Option<&str>,
        query: &str,
        max_files: usize,
    ) -> String {
        let mut out = String::new();
        let mut scored: HashMap<String, i32> = HashMap::new();

        if let Some(active) = active_rel {
            *scored.entry(active.to_string()).or_insert(0) += 100;
            for rel in self.related_files(active) {
                *scored.entry(rel).or_insert(0) += 60;
            }
            if let Some(git_hist) = recent_git_history(root, active) {
                out.push_str(&format!("Recent Git history for `{active}`:\n{git_hist}\n"));
            }
        }

        let words: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| w.len() >= 3)
            .map(|w| w.to_lowercase())
            .collect();

        for w in &words {
            if let Some(indices) = self.by_name.get(w) {
                for &i in indices.iter().take(8) {
                    if let Some(sym) = self.symbols.get(i) {
                        *scored.entry(sym.rel_path.clone()).or_insert(0) += 40;
                    }
                }
            }
        }

        let mut ranked: Vec<(String, i32)> = scored.into_iter().collect();
        ranked.sort_by_key(|a| std::cmp::Reverse(a.1));

        if !ranked.is_empty() {
            out.push_str("Relevant codebase files & symbols:\n");
            for (rel, score) in ranked.into_iter().take(max_files) {
                let sym_count = self.by_file.get(&rel).map(|v| v.len()).unwrap_or(0);
                out.push_str(&format!("- `{rel}` (score {score}, {sym_count} symbols)\n"));
            }
        }

        if !self.docs_and_specs.is_empty() {
            let docs: Vec<&str> = self.docs_and_specs.iter().take(6).map(|s| s.as_str()).collect();
            out.push_str(&format!("Project docs/specs: {}\n", docs.join(", ")));
        }
        out
    }
}

fn recent_git_history(root: &Path, rel_path: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["log", "-n", "4", "--oneline", "--", rel_path])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_index_and_links_apex_tests() {
        let tmp = std::env::temp_dir().join("billes_ide_code_index_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("classes")).unwrap();
        fs::write(
            tmp.join("classes/AccountService.cls"),
            "public with sharing class AccountService {\n    public static void sync() {}\n}\n",
        )
        .unwrap();
        fs::write(
            tmp.join("classes/AccountServiceTest.cls"),
            "@IsTest\nprivate class AccountServiceTest {\n    @IsTest static void testSync() { AccountService.sync(); }\n}\n",
        )
        .unwrap();

        let files = vec![
            WorkspaceFile {
                name: "AccountService.cls".to_string(),
                rel_path: "classes/AccountService.cls".to_string(),
                abs_path: tmp.join("classes/AccountService.cls"),
                kind: SfFileKind::ApexClass,
            },
            WorkspaceFile {
                name: "AccountServiceTest.cls".to_string(),
                rel_path: "classes/AccountServiceTest.cls".to_string(),
                abs_path: tmp.join("classes/AccountServiceTest.cls"),
                kind: SfFileKind::ApexClass,
            },
        ];

        let idx = CodeIndex::build_for_workspace(&tmp, &files);
        let defs = idx.find_definitions("AccountService");
        assert!(!defs.is_empty());
        let related = idx.related_files("classes/AccountService.cls");
        assert!(related.iter().any(|r| r == "classes/AccountServiceTest.cls"));
        let refs = idx.find_references(&tmp, "AccountService", &files, 10);
        assert!(refs.len() >= 2);
        let _ = fs::remove_dir_all(&tmp);
    }
}
