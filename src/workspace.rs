use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SfFileKind {
    ApexClass,
    ApexTrigger,
    FlowMetadata,
    XmlMetadata,
    LwcComponent,
    RustSource,
    ConfigJson,
    Markdown,
    Other,
}

impl SfFileKind {
    pub fn from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();
        if name.ends_with(".cls") || name.ends_with(".apex") {
            Self::ApexClass
        } else if name.ends_with(".trigger") {
            Self::ApexTrigger
        } else if name.ends_with(".flow-meta.xml") {
            Self::FlowMetadata
        } else if name.ends_with(".xml") {
            Self::XmlMetadata
        } else if name.ends_with(".js") || name.ends_with(".html") || name.ends_with(".css") || name.ends_with(".ts") || name.ends_with(".tsx") {
            Self::LwcComponent
        } else if name.ends_with(".rs") || name.ends_with(".toml") {
            Self::RustSource
        } else if name.ends_with(".json") {
            Self::ConfigJson
        } else if name.ends_with(".md") {
            Self::Markdown
        } else {
            Self::Other
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            Self::ApexClass => "APEX",
            Self::ApexTrigger => "TRIG",
            Self::FlowMetadata => "FLOW",
            Self::XmlMetadata => "XML",
            Self::LwcComponent => "LWC",
            Self::RustSource => "RUST",
            Self::ConfigJson => "JSON",
            Self::Markdown => "MD",
            Self::Other => "FILE",
        }
    }

    #[allow(dead_code)]
    pub fn icon(&self) -> &'static str {
        match self {
            Self::ApexClass => "CLS",
            Self::ApexTrigger => "TRG",
            Self::FlowMetadata => "FLW",
            Self::XmlMetadata => "XML",
            Self::LwcComponent => "LWC",
            Self::RustSource => "RS",
            Self::ConfigJson => "{}",
            Self::Markdown => "MD",
            Self::Other => "·",
        }
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceFile {
    pub name: String,
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub kind: SfFileKind,
}

#[derive(Clone, Debug)]
pub enum ExplorerNode {
    Dir {
        name: String,
        rel_path: String,
        children: Vec<ExplorerNode>,
    },
    File(WorkspaceFile),
}

#[derive(Clone, Debug)]
pub struct GitFileChange {
    pub path: String,
    pub status: char,
    pub staged: bool,
}

#[derive(Clone, Debug)]
pub struct GitCommitEntry {
    pub hash: String,
    pub author: String,
    pub when: String,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct GitSummary {
    pub is_repo: bool,
    pub user_name: String,
    pub user_email: String,
    pub has_upstream: bool,
    pub branch: String,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub stashes: Vec<String>,
    pub commits: Vec<GitCommitEntry>,
    pub modified_count: usize,
    pub added_count: usize,
    pub statuses: HashMap<String, char>,
    pub changes: Vec<GitFileChange>,
}

#[derive(Clone, Debug)]
pub struct FlowNodeSummary {
    pub tag: String,
    pub name: String,
    pub label: String,
    pub line: usize,
}

pub fn scan_workspace_files(root: &Path, limit: usize) -> Vec<WorkspaceFile> {
    let mut files = Vec::new();
    let walker = WalkDir::new(root)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_str().unwrap_or("");
            !matches!(
                name,
                ".git" | "node_modules" | "dist" | "target" | ".sfdx" | ".sf" | "coverage"
            )
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let abs_path = entry.path().to_path_buf();
        let rel_path = abs_path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| abs_path.to_string_lossy().to_string());
        let name = abs_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&rel_path)
            .to_string();
        let kind = SfFileKind::from_path(&abs_path);
        files.push(WorkspaceFile {
            name,
            rel_path,
            abs_path,
            kind,
        });
        if files.len() >= limit {
            break;
        }
    }

    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    files
}

#[derive(Default)]
struct DirBuilder<'a> {
    dirs: BTreeMap<&'a str, DirBuilder<'a>>,
    files: Vec<WorkspaceFile>,
}

impl<'a> DirBuilder<'a> {
    fn insert_path(&mut self, rel_path: &'a str, file: WorkspaceFile) {
        let mut current = self;
        let mut rest = rel_path;
        while let Some((dir_name, tail)) = rest.split_once('/') {
            current = current.dirs.entry(dir_name).or_default();
            rest = tail;
        }
        current.files.push(file);
    }

    fn into_nodes(self, prefix: &str) -> Vec<ExplorerNode> {
        let mut out = Vec::with_capacity(self.dirs.len() + self.files.len());
        let mut dirs: Vec<(&'a str, DirBuilder<'a>)> = self.dirs.into_iter().collect();
        dirs.sort_by(|(a, _), (b, _)| {
            a.starts_with('.')
                .cmp(&b.starts_with('.'))
                .then_with(|| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
        });
        for (dir_name, child) in dirs {
            let name = dir_name.to_string();
            let rel_path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let children = child.into_nodes(&rel_path);
            out.push(ExplorerNode::Dir {
                name,
                rel_path,
                children,
            });
        }
        let mut files = self.files;
        files.sort_by(|a, b| {
            a.name
                .starts_with('.')
                .cmp(&b.name.starts_with('.'))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        for file in files {
            out.push(ExplorerNode::File(file));
        }
        out
    }
}

/// Returns `true` if `haystack` contains `needle_lower` (which must already be lowercase),
/// using a zero-allocation ASCII byte-window scan whenever both strings are ASCII.
fn contains_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let needle_bytes = needle_lower.as_bytes();
        let hay_bytes = haystack.as_bytes();
        if needle_bytes.len() > hay_bytes.len() {
            return false;
        }
        return hay_bytes
            .windows(needle_bytes.len())
            .any(|w| w.eq_ignore_ascii_case(needle_bytes));
    }
    haystack.to_lowercase().contains(needle_lower)
}

pub fn build_explorer_tree(files: &[WorkspaceFile], filter: &str) -> Vec<ExplorerNode> {
    let trimmed = filter.trim();
    let filter_lower = if trimmed.is_empty() {
        String::new()
    } else {
        trimmed.to_lowercase()
    };
    let mut root = DirBuilder::default();
    for file in files {
        if !contains_case_insensitive(&file.rel_path, &filter_lower) {
            continue;
        }
        root.insert_path(&file.rel_path, file.clone());
    }
    root.into_nodes("")
}

pub fn is_companion_meta_xml(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".cls-meta.xml")
        || lower.ends_with(".trigger-meta.xml")
        || lower.ends_with(".js-meta.xml")
        || lower.ends_with(".page-meta.xml")
        || lower.ends_with(".component-meta.xml")
}

pub fn dir_has_git_changes(nodes: &[ExplorerNode], git_statuses: &HashMap<String, char>) -> bool {
    for n in nodes {
        match n {
            ExplorerNode::File(f) => {
                if git_statuses.contains_key(&f.rel_path) {
                    return true;
                }
            }
            ExplorerNode::Dir { children, .. } => {
                if dir_has_git_changes(children, git_statuses) {
                    return true;
                }
            }
        }
    }
    false
}

fn matches_smart_filter(
    file: &WorkspaceFile,
    filter_lower: &str,
    git_statuses: &HashMap<String, char>,
) -> bool {
    if filter_lower.is_empty() {
        return true;
    }
    for token in filter_lower.split_whitespace() {
        if let Some(t) = token.strip_prefix("type:") {
            let ok = match t {
                "apex" => matches!(file.kind, SfFileKind::ApexClass | SfFileKind::ApexTrigger),
                "lwc" => file.kind == SfFileKind::LwcComponent,
                "flow" => file.kind == SfFileKind::FlowMetadata,
                "perm" | "perms" => {
                    let l = file.rel_path.to_ascii_lowercase();
                    l.ends_with(".permissionset-meta.xml") || l.ends_with(".profile-meta.xml")
                }
                _ => contains_case_insensitive(&file.rel_path, t),
            };
            if !ok {
                return false;
            }
        } else if token == "git:changed" {
            if !git_statuses.contains_key(&file.rel_path) {
                return false;
            }
        } else if !contains_case_insensitive(&file.rel_path, token) {
            return false;
        }
    }
    true
}

fn compact_single_child_dirs(nodes: Vec<ExplorerNode>) -> Vec<ExplorerNode> {
    nodes
        .into_iter()
        .map(|node| match node {
            ExplorerNode::Dir {
                mut name,
                mut rel_path,
                mut children,
            } => {
                children = compact_single_child_dirs(children);
                while children.len() == 1 && matches!(&children[0], ExplorerNode::Dir { .. }) {
                    if let Some(ExplorerNode::Dir {
                        name: sub_name,
                        rel_path: sub_rel,
                        children: sub_children,
                    }) = children.pop()
                    {
                        name = format!("{name}/{sub_name}");
                        rel_path = sub_rel;
                        children = sub_children;
                    }
                }
                ExplorerNode::Dir {
                    name,
                    rel_path,
                    children,
                }
            }
            other => other,
        })
        .collect()
}

pub fn build_explorer_tree_with_options(
    files: &[WorkspaceFile],
    filter: &str,
    git_statuses: &HashMap<String, char>,
    sf_mode: bool,
    compact_folders: bool,
) -> Vec<ExplorerNode> {
    let trimmed = filter.trim();
    let filter_lower = if trimmed.is_empty() {
        String::new()
    } else {
        trimmed.to_lowercase()
    };

    if sf_mode {
        let mut apex_classes = Vec::new();
        let mut apex_triggers = Vec::new();
        let mut lwc = Vec::new();
        let mut flows = Vec::new();
        let mut perms = Vec::new();
        let mut objects = Vec::new();
        let mut other_meta = Vec::new();

        for file in files {
            if !matches_smart_filter(file, &filter_lower, git_statuses) {
                continue;
            }
            let lower = file.rel_path.to_ascii_lowercase();
            match file.kind {
                SfFileKind::ApexClass => apex_classes.push(ExplorerNode::File(file.clone())),
                SfFileKind::ApexTrigger => apex_triggers.push(ExplorerNode::File(file.clone())),
                SfFileKind::LwcComponent => lwc.push(ExplorerNode::File(file.clone())),
                SfFileKind::FlowMetadata => flows.push(ExplorerNode::File(file.clone())),
                _ if lower.ends_with(".permissionset-meta.xml")
                    || lower.ends_with(".profile-meta.xml") =>
                {
                    perms.push(ExplorerNode::File(file.clone()))
                }
                _ if lower.contains("/objects/") => objects.push(ExplorerNode::File(file.clone())),
                _ if lower.ends_with("-meta.xml") => other_meta.push(ExplorerNode::File(file.clone())),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for (group_name, group_rel, items) in [
            ("Apex Classes", "sf:classes", apex_classes),
            ("Apex Triggers", "sf:triggers", apex_triggers),
            ("LWC Components", "sf:lwc", lwc),
            ("Flows", "sf:flows", flows),
            ("PermSets & Profiles", "sf:perms", perms),
            ("Objects & Fields", "sf:objects", objects),
            ("Other Metadata", "sf:other", other_meta),
        ] {
            if !items.is_empty() {
                out.push(ExplorerNode::Dir {
                    name: group_name.to_string(),
                    rel_path: group_rel.to_string(),
                    children: items,
                });
            }
        }
        return out;
    }

    let mut root = DirBuilder::default();
    for file in files {
        if !matches_smart_filter(file, &filter_lower, git_statuses) {
            continue;
        }
        root.insert_path(&file.rel_path, file.clone());
    }
    let nodes = root.into_nodes("");
    if compact_folders {
        compact_single_child_dirs(nodes)
    } else {
        nodes
    }
}

pub fn default_expanded_dirs(nodes: &[ExplorerNode]) -> HashSet<String> {
    let mut set = HashSet::new();
    for node in nodes {
        if let ExplorerNode::Dir { rel_path, children, .. } = node {
            set.insert(rel_path.clone());
            for child in children {
                if let ExplorerNode::Dir { rel_path: sub, .. } = child {
                    set.insert(sub.clone());
                }
            }
        }
    }
    set
}

pub fn collect_all_dir_paths(nodes: &[ExplorerNode]) -> HashSet<String> {
    let mut set = HashSet::new();
    for node in nodes {
        if let ExplorerNode::Dir { rel_path, children, .. } = node {
            set.insert(rel_path.clone());
            set.extend(collect_all_dir_paths(children));
        }
    }
    set
}

pub fn load_git_summary(root: &Path) -> GitSummary {
    let mut summary = GitSummary {
        is_repo: Command::new("git")
            .args(["rev-parse", "--is-inside-work-tree"])
            .current_dir(root)
            .output()
            .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true"),
        ..Default::default()
    };

    if let Ok(out) = Command::new("git")
        .args(["config", "user.name"])
        .current_dir(root)
        .output()
        && out.status.success() {
            summary.user_name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }
    if let Ok(out) = Command::new("git")
        .args(["config", "user.email"])
        .current_dir(root)
        .output()
        && out.status.success() {
            summary.user_email = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }

    if !summary.is_repo {
        summary.branch = "no-git".to_string();
        return summary;
    }

    if let Ok(out) = Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(root)
        .output()
    {
        summary.branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    }
    if summary.branch.is_empty() {
        summary.branch = "main".to_string();
    }

    summary.has_upstream = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .current_dir(root)
        .output()
        .is_ok_and(|o| o.status.success());

    if let Ok(out) = Command::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .current_dir(root)
        .output()
    {
        summary.branches = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
    }

    if let Ok(out) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() < 4 {
                continue;
            }
            let x = line.chars().next().unwrap_or(' ');
            let y = line.chars().nth(1).unwrap_or(' ');
            let path = line[3..].trim().trim_matches('"').replace('\\', "/");
            let staged = x != ' ' && x != '?';
            let ch = if x == '?' || x == 'A' || y == 'A' {
                summary.added_count += 1;
                'A'
            } else if x == 'D' || y == 'D' {
                summary.modified_count += 1;
                'D'
            } else {
                summary.modified_count += 1;
                'M'
            };
            summary.statuses.insert(path.clone(), ch);
            summary.changes.push(GitFileChange {
                path,
                status: ch,
                staged,
            });
        }
    }

    if let Ok(out) = Command::new("git")
        .args(["remote", "-v"])
        .current_dir(root)
        .output()
    {
        let mut seen = HashSet::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let mut parts = line.split_whitespace();
            if let (Some(name), Some(url)) = (parts.next(), parts.next()) {
                let entry = format!("{name}  {url}");
                if seen.insert(entry.clone()) {
                    summary.remotes.push(entry);
                }
            }
        }
    }

    if let Ok(out) = Command::new("git")
        .args(["stash", "list", "--oneline", "-n", "15"])
        .current_dir(root)
        .output()
    {
        summary.stashes = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
    }

    if let Ok(out) = Command::new("git")
        .args(["log", "-n", "20", "--pretty=format:%h|%an|%ar|%s"])
        .current_dir(root)
        .output()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let mut parts = line.splitn(4, '|');
            if let (Some(hash), Some(author), Some(when), Some(message)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            {
                summary.commits.push(GitCommitEntry {
                    hash: hash.to_string(),
                    author: author.to_string(),
                    when: when.to_string(),
                    message: message.to_string(),
                });
            }
        }
    }
    summary
}

pub fn is_sfdx_project(root: &Path) -> bool {
    root.join("sfdx-project.json").exists()
}

/// Lightweight native Rust Flow XML parser extracting Flow elements for GPU canvas preview.
pub fn parse_flow_nodes(xml: &str) -> Vec<FlowNodeSummary> {
    let tags = [
        "start",
        "decisions",
        "assignments",
        "recordLookups",
        "recordCreates",
        "recordUpdates",
        "loops",
        "actionCalls",
        "screens",
    ];
    let mut nodes = Vec::new();
    for tag in tags {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut cursor = 0;
        while let Some(start_idx) = xml[cursor..].find(&open) {
            let abs_start = cursor + start_idx + open.len();
            if let Some(end_idx) = xml[abs_start..].find(&close) {
                let block = &xml[abs_start..abs_start + end_idx];
                let name = extract_xml_tag(block, "name").unwrap_or_else(|| tag.to_string());
                let label = extract_xml_tag(block, "label").unwrap_or_else(|| name.clone());
                let line = xml[..cursor + start_idx].bytes().filter(|&b| b == b'\n').count() + 1;
                nodes.push(FlowNodeSummary {
                    tag: tag.to_string(),
                    name,
                    label,
                    line,
                });
                cursor = abs_start + end_idx + close.len();
            } else {
                break;
            }
        }
    }
    nodes
}

fn extract_xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(block[start..end].trim().to_string())
}

pub fn read_text_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))
}

pub fn write_text_file(path: &Path, content: &str) -> Result<(), String> {
    fs::write(path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

#[cfg(test)]
mod explorer_v2_tests {
    use super::*;

    #[test]
    fn smart_filter_tokens_compact_folders_and_sf_mode() {
        let files = vec![
            WorkspaceFile {
                name: "LeadSvc.cls".into(),
                rel_path: "force-app/main/default/classes/LeadSvc.cls".into(),
                abs_path: PathBuf::from("force-app/main/default/classes/LeadSvc.cls"),
                kind: SfFileKind::ApexClass,
            },
            WorkspaceFile {
                name: "leadCard.js".into(),
                rel_path: "force-app/main/default/lwc/leadCard/leadCard.js".into(),
                abs_path: PathBuf::from("force-app/main/default/lwc/leadCard/leadCard.js"),
                kind: SfFileKind::LwcComponent,
            },
        ];
        let mut git = HashMap::new();
        git.insert("force-app/main/default/classes/LeadSvc.cls".into(), 'M');

        let compact =
            build_explorer_tree_with_options(&files, "type:apex git:changed", &git, false, true);
        assert_eq!(compact.len(), 1);
        match &compact[0] {
            ExplorerNode::Dir { name, .. } => assert_eq!(name, "force-app/main/default/classes"),
            _ => panic!("expected compacted dir"),
        }

        let sf_tree = build_explorer_tree_with_options(&files, "", &git, true, false);
        assert_eq!(sf_tree.len(), 2);
        assert!(dir_has_git_changes(&sf_tree, &git));
        assert!(is_companion_meta_xml("LeadSvc.cls-meta.xml"));

        let uncompacted = build_explorer_tree(&files, "");
        let all_dirs = collect_all_dir_paths(&uncompacted);
        assert!(all_dirs.contains("force-app"));
        assert!(all_dirs.contains("force-app/main/default/classes"));
        assert!(all_dirs.contains("force-app/main/default/lwc/leadCard"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flow_xml_elements_for_gpu_preview() {
        let xml = r#"
            <Flow>
                <decisions><name>Check_Revenue</name><label>Check Revenue</label></decisions>
                <recordUpdates><name>Set_Gold_Tier</name><label>Set Gold Tier</label></recordUpdates>
            </Flow>
        "#;
        let nodes = parse_flow_nodes(xml);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].tag, "decisions");
        assert_eq!(nodes[0].label, "Check Revenue");
        assert_eq!(nodes[0].line, 3);
        assert_eq!(nodes[1].tag, "recordUpdates");
        assert_eq!(nodes[1].name, "Set_Gold_Tier");
        assert_eq!(nodes[1].line, 4);
    }

    #[test]
    fn classifies_salesforce_file_kinds() {
        assert_eq!(SfFileKind::from_path(Path::new("AccountHandler.cls")), SfFileKind::ApexClass);
        assert_eq!(SfFileKind::from_path(Path::new("AccountTrigger.trigger")), SfFileKind::ApexTrigger);
        assert_eq!(SfFileKind::from_path(Path::new("TierFlow.flow-meta.xml")), SfFileKind::FlowMetadata);
        assert_eq!(SfFileKind::from_path(Path::new("AccountHandler.cls-meta.xml")), SfFileKind::XmlMetadata);
        assert_eq!(SfFileKind::from_path(Path::new("accountCard.js")), SfFileKind::LwcComponent);
        assert_eq!(SfFileKind::from_path(Path::new("src/main.rs")), SfFileKind::RustSource);
    }

    #[test]
    fn builds_hierarchical_explorer_tree() {
        let files = vec![
            WorkspaceFile {
                name: "LeadService.cls".to_string(),
                rel_path: "force-app/classes/LeadService.cls".to_string(),
                abs_path: PathBuf::from("force-app/classes/LeadService.cls"),
                kind: SfFileKind::ApexClass,
            },
            WorkspaceFile {
                name: "package.json".to_string(),
                rel_path: "package.json".to_string(),
                abs_path: PathBuf::from("package.json"),
                kind: SfFileKind::ConfigJson,
            },
        ];
        let tree = build_explorer_tree(&files, "");
        assert_eq!(tree.len(), 2);
        assert!(matches!(&tree[0], ExplorerNode::Dir { name, .. } if name == "force-app"));
        assert!(matches!(&tree[1], ExplorerNode::File(f) if f.name == "package.json"));
    }

    #[test]
    fn filters_explorer_tree_case_insensitively_across_nested_paths() {
        let files = vec![
            WorkspaceFile {
                name: "LeadService.cls".to_string(),
                rel_path: "force-app/main/default/classes/LeadService.cls".to_string(),
                abs_path: PathBuf::from("force-app/main/default/classes/LeadService.cls"),
                kind: SfFileKind::ApexClass,
            },
            WorkspaceFile {
                name: "AccountHandler.cls".to_string(),
                rel_path: "force-app/main/default/classes/AccountHandler.cls".to_string(),
                abs_path: PathBuf::from("force-app/main/default/classes/AccountHandler.cls"),
                kind: SfFileKind::ApexClass,
            },
            WorkspaceFile {
                name: "README.md".to_string(),
                rel_path: "docs/README.md".to_string(),
                abs_path: PathBuf::from("docs/README.md"),
                kind: SfFileKind::Other,
            },
        ];

        let by_dir = build_explorer_tree(&files, "  CLASSES  ");
        assert_eq!(by_dir.len(), 1);
        match &by_dir[0] {
            ExplorerNode::Dir { name, rel_path, children } => {
                assert_eq!(name, "force-app");
                assert_eq!(rel_path, "force-app");
                assert_eq!(children.len(), 1);
            }
            ExplorerNode::File(_) => panic!("expected force-app directory"),
        }

        let by_file = build_explorer_tree(&files, "leadservice");
        assert_eq!(by_file.len(), 1);

        let no_match = build_explorer_tree(&files, "nonexistent_symbol");
        assert!(no_match.is_empty());
    }

    #[test]
    fn contains_case_insensitive_handles_ascii_and_unicode() {
        assert!(contains_case_insensitive("force-app/Classes/Lead.cls", ""));
        assert!(contains_case_insensitive("force-app/Classes/Lead.cls", "classes/lead"));
        assert!(!contains_case_insensitive("short", "longer_needle"));
        assert!(contains_case_insensitive("docs/CaféNotes.md", "café"));
        assert!(!contains_case_insensitive("docs/CaféNotes.md", "coffee"));
    }
}
