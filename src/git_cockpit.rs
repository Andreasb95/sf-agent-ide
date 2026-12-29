use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitGraphNode {
    pub hash: String,
    pub short_hash: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub author: String,
    pub relative_date: String,
    pub subject: String,
    pub lane: usize,
    pub color_idx: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: String,
    pub head: String,
    pub branch: String,
    pub is_bare: bool,
    pub is_detached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflogEntry {
    pub selector: String,
    pub short_hash: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHistoryEntry {
    pub short_hash: String,
    pub author: String,
    pub relative_date: String,
    pub subject: String,
}

fn run_git_stdout(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(root);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("git spawn failed: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn parse_commit_graph_output(raw: &str) -> Vec<CommitGraphNode> {
    let mut nodes = Vec::new();
    let mut active_lanes: Vec<Option<String>> = Vec::new();
    let mut lane_colors: HashMap<String, usize> = HashMap::new();
    let mut next_color = 0usize;

    for line in raw.lines() {
        let parts: Vec<&str> = line.split('\x1f').collect();
        if parts.len() < 6 {
            continue;
        }
        let hash = parts[0].trim().to_string();
        if hash.is_empty() {
            continue;
        }
        let short_hash: String = hash.chars().take(7).collect();
        let parents: Vec<String> = parts[1]
            .split_whitespace()
            .map(ToString::to_string)
            .collect();
        let refs: Vec<String> = parts[2]
            .split(',')
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        let author = parts[3].trim().to_string();
        let relative_date = parts[4].trim().to_string();
        let subject = parts[5].trim().to_string();

        // Assign lane
        let lane = if let Some(idx) = active_lanes
            .iter()
            .position(|slot| slot.as_deref() == Some(hash.as_str()))
        {
            idx
        } else if let Some(empty_idx) = active_lanes.iter().position(Option::is_none) {
            active_lanes[empty_idx] = Some(hash.clone());
            empty_idx
        } else {
            active_lanes.push(Some(hash.clone()));
            active_lanes.len() - 1
        };

        let color_idx = *lane_colors.entry(hash.clone()).or_insert_with(|| {
            let c = next_color;
            next_color = next_color.wrapping_add(1);
            c
        });

        // Replace current lane with first parent, allocate lanes for merge parents
        if let Some(first_parent) = parents.first() {
            active_lanes[lane] = Some(first_parent.clone());
            lane_colors.entry(first_parent.clone()).or_insert(color_idx);
        } else {
            active_lanes[lane] = None;
        }
        for extra_parent in parents.iter().skip(1) {
            if !active_lanes
                .iter()
                .any(|s| s.as_deref() == Some(extra_parent.as_str()))
            {
                let c = next_color;
                next_color = next_color.wrapping_add(1);
                lane_colors.entry(extra_parent.clone()).or_insert(c);
                if let Some(empty_idx) = active_lanes.iter().position(Option::is_none) {
                    active_lanes[empty_idx] = Some(extra_parent.clone());
                } else {
                    active_lanes.push(Some(extra_parent.clone()));
                }
            }
        }

        nodes.push(CommitGraphNode {
            hash,
            short_hash,
            parents,
            refs,
            author,
            relative_date,
            subject,
            lane,
            color_idx,
        });
    }
    nodes
}

pub fn load_commit_graph(root: &Path, limit: usize) -> Result<Vec<CommitGraphNode>, String> {
    let lim = limit.to_string();
    let raw = run_git_stdout(
        root,
        &[
            "log",
            "--all",
            "--topo-order",
            "--format=%H%x1f%P%x1f%D%x1f%an%x1f%ar%x1f%s",
            "-n",
            &lim,
        ],
    )?;
    Ok(parse_commit_graph_output(&raw))
}

pub fn parse_worktrees_porcelain(raw: &str) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut path = String::new();
    let mut head = String::new();
    let mut branch = String::new();
    let mut is_bare = false;
    let mut is_detached = false;

    let flush = |entries: &mut Vec<WorktreeEntry>,
                 path: &mut String,
                 head: &mut String,
                 branch: &mut String,
                 is_bare: &mut bool,
                 is_detached: &mut bool| {
        if !path.is_empty() {
            entries.push(WorktreeEntry {
                path: std::mem::take(path),
                head: std::mem::take(head),
                branch: std::mem::take(branch),
                is_bare: *is_bare,
                is_detached: *is_detached,
            });
            *is_bare = false;
            *is_detached = false;
        }
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(
                &mut entries,
                &mut path,
                &mut head,
                &mut branch,
                &mut is_bare,
                &mut is_detached,
            );
        } else if let Some(rest) = trimmed.strip_prefix("worktree ") {
            path = rest.to_string();
        } else if let Some(rest) = trimmed.strip_prefix("HEAD ") {
            head = rest.chars().take(7).collect();
        } else if let Some(rest) = trimmed.strip_prefix("branch ") {
            branch = rest.strip_prefix("refs/heads/").unwrap_or(rest).to_string();
        } else if trimmed == "bare" {
            is_bare = true;
        } else if trimmed == "detached" {
            is_detached = true;
        }
    }
    flush(
        &mut entries,
        &mut path,
        &mut head,
        &mut branch,
        &mut is_bare,
        &mut is_detached,
    );
    entries
}

pub fn load_worktrees(root: &Path) -> Result<Vec<WorktreeEntry>, String> {
    let raw = run_git_stdout(root, &["worktree", "list", "--porcelain"])?;
    Ok(parse_worktrees_porcelain(&raw))
}

pub fn parse_reflog_output(raw: &str) -> Vec<ReflogEntry> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\x1f');
            let selector = parts.next()?.trim().to_string();
            let short_hash = parts.next()?.trim().to_string();
            let message = parts.next()?.trim().to_string();
            Some(ReflogEntry {
                selector,
                short_hash,
                message,
            })
        })
        .collect()
}

pub fn load_reflog(root: &Path, limit: usize) -> Result<Vec<ReflogEntry>, String> {
    let lim = limit.to_string();
    let raw = run_git_stdout(root, &["reflog", "-n", &lim, "--format=%gd%x1f%h%x1f%gs"])?;
    Ok(parse_reflog_output(&raw))
}

pub fn load_file_history(
    root: &Path,
    rel_path: &str,
    limit: usize,
) -> Result<Vec<FileHistoryEntry>, String> {
    let lim = limit.to_string();
    let raw = run_git_stdout(
        root,
        &[
            "log",
            "-n",
            &lim,
            "--follow",
            "--format=%h%x1f%an%x1f%ar%x1f%s",
            "--",
            rel_path,
        ],
    )?;
    Ok(raw
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\x1f');
            Some(FileHistoryEntry {
                short_hash: parts.next()?.trim().to_string(),
                author: parts.next()?.trim().to_string(),
                relative_date: parts.next()?.trim().to_string(),
                subject: parts.next()?.trim().to_string(),
            })
        })
        .collect())
}

pub fn compute_branch_salesforce_delta(
    root: &Path,
    base_ref: &str,
    target_ref: &str,
) -> Result<Vec<String>, String> {
    let range = format!("{base_ref}..{target_ref}");
    let raw = run_git_stdout(root, &["diff", "--name-only", &range])?;
    Ok(raw
        .lines()
        .map(|l| l.trim().replace('\\', "/"))
        .filter(|p| {
            !p.is_empty()
                && (p.contains("force-app/")
                    || p.ends_with(".cls")
                    || p.ends_with(".trigger")
                    || p.ends_with("-meta.xml")
                    || p.contains("/lwc/"))
        })
        .collect())
}

pub fn suggest_conventional_commit(staged_paths: &[String], branch: &str) -> String {
    if staged_paths.is_empty() {
        return format!("chore({branch}): update workspace");
    }
    let has_apex = staged_paths.iter().any(|p| p.ends_with(".cls") || p.ends_with(".trigger"));
    let has_lwc = staged_paths.iter().any(|p| p.contains("/lwc/"));
    let has_perm = staged_paths
        .iter()
        .any(|p| p.ends_with(".permissionset-meta.xml") || p.ends_with(".profile-meta.xml"));
    let has_rust = staged_paths.iter().any(|p| p.ends_with(".rs"));
    let scope = if has_apex {
        "apex"
    } else if has_lwc {
        "lwc"
    } else if has_perm {
        "security"
    } else if has_rust {
        "ide"
    } else {
        "repo"
    };
    let first = staged_paths
        .first()
        .and_then(|p| p.rsplit('/').next())
        .unwrap_or("files");
    if staged_paths.len() == 1 {
        format!("feat({scope}): update {first}")
    } else {
        format!(
            "feat({scope}): update {first} and {} other file(s)",
            staged_paths.len() - 1
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commit_graph_and_assigns_lanes() {
        let raw = "\
aaaa1111\x1fbbbb2222 cccc3333\x1fHEAD -> main\x1fAndreas\x1f2 hours ago\x1fMerge feature
bbbb2222\x1fdddd4444\x1f\x1fAndreas\x1f3 hours ago\x1fBase work
cccc3333\x1fdddd4444\x1ffeature/x\x1fBob\x1f4 hours ago\x1fFeature work
";
        let nodes = parse_commit_graph_output(raw);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].lane, 0);
        assert_eq!(nodes[1].lane, 0);
        assert_eq!(nodes[2].lane, 1);
        assert_eq!(nodes[0].refs, vec!["HEAD -> main"]);
    }

    #[test]
    fn parses_worktrees_and_reflog() {
        let wt_raw = "worktree C:/repo\nHEAD abcdef123456\nbranch refs/heads/master\n\nworktree C:/repo-wt\nHEAD 1234567890ab\nbranch refs/heads/feat/test\n";
        let wts = parse_worktrees_porcelain(wt_raw);
        assert_eq!(wts.len(), 2);
        assert_eq!(wts[0].branch, "master");
        assert_eq!(wts[1].branch, "feat/test");

        let rl = parse_reflog_output("HEAD@{0}\x1fabc1234\x1fcommit: feat\n");
        assert_eq!(rl.len(), 1);
        assert_eq!(rl[0].selector, "HEAD@{0}");
    }

    #[test]
    fn suggests_conventional_commit_from_staged_paths() {
        let msg = suggest_conventional_commit(
            &["force-app/main/default/classes/LeadService.cls".into()],
            "feat/lead",
        );
        assert_eq!(msg, "feat(apex): update LeadService.cls");
    }
}
