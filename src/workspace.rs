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
struct DirBuilder {
    dirs: BTreeMap<String, DirBuilder>,
    files: Vec<WorkspaceFile>,
}

impl DirBuilder {
    fn insert(&mut self, parts: &[&str], file: WorkspaceFile) {
        if parts.len() <= 1 {
            self.files.push(file);
            return;
        }
        let dir_name = parts[0].to_string();
        self.dirs.entry(dir_name).or_default().insert(&parts[1..], file);
    }

    fn into_nodes(self, prefix: &str) -> Vec<ExplorerNode> {
        let mut out = Vec::new();
        for (name, child) in self.dirs {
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
        for file in self.files {
            out.push(ExplorerNode::File(file));
        }
        out
    }
}

pub fn build_explorer_tree(files: &[WorkspaceFile], filter: &str) -> Vec<ExplorerNode> {
    let filter_lower = filter.trim().to_lowercase();
    let mut root = DirBuilder::default();
    for file in files {
        if !filter_lower.is_empty() && !file.rel_path.to_lowercase().contains(&filter_lower) {
            continue;
        }
        let parts: Vec<&str> = file.rel_path.split('/').collect();
        root.insert(&parts, file.clone());
    }
    root.into_nodes("")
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
}
