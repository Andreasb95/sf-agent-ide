use crate::editor::replace_all_in_text;
use crate::harness_bridge::BridgeEvent;
use ignore::WalkBuilder;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;

#[derive(Clone, Debug)]
pub struct ProjectSearchMatch {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub line: usize,
    pub preview: String,
}

pub fn spawn_project_search(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    query: String,
    use_regex: bool,
    case_sensitive: bool,
) {
    thread::spawn(move || {
        let results = run_project_search(&root, &query, use_regex, case_sensitive, 300);
        let _ = tx.send(BridgeEvent::SearchResults(results));
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn run_project_search(
    root: &PathBuf,
    query: &str,
    use_regex: bool,
    case_sensitive: bool,
    max_matches: usize,
) -> Vec<ProjectSearchMatch> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let pattern = if use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let full_pattern = if case_sensitive {
        pattern
    } else {
        format!("(?i){pattern}")
    };
    let Ok(re) = Regex::new(&full_pattern) else {
        return Vec::new();
    };

    let mut matches = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .max_depth(Some(7))
        .build();

    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let abs_path = entry.path().to_path_buf();
        let rel_path = abs_path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| abs_path.to_string_lossy().to_string());
        if rel_path.starts_with(".git/") || rel_path.starts_with("dist/") || rel_path.starts_with("target/") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&abs_path) else {
            continue;
        };
        for (idx, line) in content.lines().enumerate() {
            if re.is_match(line) {
                matches.push(ProjectSearchMatch {
                    rel_path: rel_path.clone(),
                    abs_path: abs_path.clone(),
                    line: idx + 1,
                    preview: line.trim().chars().take(120).collect(),
                });
                if matches.len() >= max_matches {
                    return matches;
                }
            }
        }
    }
    matches
}

pub fn replace_across_project(
    root: &Path,
    query: &str,
    replacement: &str,
    use_regex: bool,
    case_sensitive: bool,
) -> Result<(usize, usize), String> {
    if query.is_empty() {
        return Ok((0, 0));
    }
    let mut files_changed = 0usize;
    let mut total_replacements = 0usize;

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .max_depth(Some(7))
        .build();

    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let abs_path = entry.path();
        let rel_path = abs_path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| abs_path.to_string_lossy().to_string());
        if rel_path.starts_with(".git/")
            || rel_path.starts_with("dist/")
            || rel_path.starts_with("target/")
            || rel_path.starts_with(".billes-ide/")
        {
            continue;
        }
        let Ok(content) = fs::read_to_string(abs_path) else {
            continue;
        };
        let (next, count) = replace_all_in_text(&content, query, replacement, use_regex, case_sensitive)?;
        if count > 0 {
            fs::write(abs_path, next).map_err(|e| format!("Failed writing {rel_path}: {e}"))?;
            files_changed += 1;
            total_replacements += count;
        }
    }

    Ok((files_changed, total_replacements))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_across_project_files() {
        let dir = std::env::temp_dir().join(format!("billes_search_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("a.cls");
        let f2 = dir.join("b.cls");
        fs::write(&f1, "OldName x = new OldName();").unwrap();
        fs::write(&f2, "No match here.").unwrap();

        let (files, count) = replace_across_project(&dir, "OldName", "NewName", false, true).unwrap();
        assert_eq!(files, 1);
        assert_eq!(count, 2);
        assert_eq!(fs::read_to_string(&f1).unwrap(), "NewName x = new NewName();");
        assert_eq!(fs::read_to_string(&f2).unwrap(), "No match here.");
        let _ = fs::remove_dir_all(&dir);
    }
}
