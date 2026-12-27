use crate::harness_bridge::BridgeEvent;
use ignore::WalkBuilder;
use regex::Regex;
use std::fs;
use std::path::PathBuf;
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
