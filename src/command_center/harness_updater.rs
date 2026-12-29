use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::harness_bridge::find_sibling_harness_dir;

const GITHUB_REPO: &str = "Andreasb95/billes-agent-harness";
const GITHUB_CLONE_URL: &str = "https://github.com/Andreasb95/billes-agent-harness.git";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HarnessUpdateChannel {
    #[default]
    StableReleases,
    MainBranch,
}

impl HarnessUpdateChannel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::StableReleases => "Stable Releases",
            Self::MainBranch => "Main (Bleeding Edge)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HarnessInstallKind {
    LocalGitRepo(PathBuf),
    GlobalNpm,
    #[default]
    NotFound,
}

impl HarnessInstallKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::LocalGitRepo(_) => "Local Git Repo",
            Self::GlobalNpm => "Global NPM CLI",
            Self::NotFound => "Not Found",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub published_at: String,
    pub html_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HarnessUpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        current: String,
        latest: String,
    },
    UpdateAvailable {
        current: String,
        latest: String,
        notes: String,
        url: String,
    },
    Updating {
        step: String,
    },
    Updated {
        version: String,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessUpdaterSettings {
    #[serde(default)]
    pub channel: HarnessUpdateChannel,
    #[serde(default = "default_true")]
    pub auto_check_on_startup: bool,
    #[serde(default)]
    pub custom_harness_path: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for HarnessUpdaterSettings {
    fn default() -> Self {
        Self {
            channel: HarnessUpdateChannel::StableReleases,
            auto_check_on_startup: true,
            custom_harness_path: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HarnessUpdaterState {
    pub install_kind: HarnessInstallKind,
    pub install_path_display: String,
    pub current_version: Option<String>,
    pub git_branch: Option<String>,
    pub git_dirty: bool,
    pub latest_release: Option<HarnessReleaseInfo>,
    pub status: HarnessUpdateStatus,
    pub settings: HarnessUpdaterSettings,
    pub logs: Vec<String>,
}

impl HarnessUpdaterState {
    pub fn push_log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
        if self.logs.len() > 80 {
            let drain = self.logs.len() - 80;
            self.logs.drain(0..drain);
        }
    }
}

fn settings_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));

    base.map(|b| b.join("billes-ide").join("harness_updater.json"))
}

pub fn load_updater_settings() -> HarnessUpdaterSettings {
    let Some(path) = settings_file_path() else {
        return HarnessUpdaterSettings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HarnessUpdaterSettings>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_updater_settings(settings: &HarnessUpdaterSettings) {
    let Some(path) = settings_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(path, json);
    }
}

fn new_hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(windows)]
fn npm_program() -> &'static str {
    "npm.cmd"
}

#[cfg(not(windows))]
fn npm_program() -> &'static str {
    "npm"
}

fn run_command_capture(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut cmd = new_hidden_command(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("Kunne ikke køre `{program}`: {err}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        let detail = if stderr.is_empty() { stdout } else { stderr };
        Err(format!("{program} {} fejlede: {detail}", args.join(" ")))
    }
}

pub fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches('v').trim_start_matches('V').to_string()
}

pub fn compare_semver(a: &str, b: &str) -> Ordering {
    let parse = |v: &str| -> (u64, u64, u64, String) {
        let clean = normalize_version(v);
        let (core, pre) = match clean.split_once('-') {
            Some((c, p)) => (c, p.to_string()),
            None => (clean.as_str(), String::new()),
        };
        let mut parts = core.split('.');
        let major = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let patch = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        (major, minor, patch, pre)
    };

    let (amaj, amin, apat, apre) = parse(a);
    let (bmaj, bmin, bpat, bpre) = parse(b);
    match (amaj, amin, apat).cmp(&(bmaj, bmin, bpat)) {
        Ordering::Equal => match (apre.is_empty(), bpre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => apre.cmp(&bpre),
        },
        other => other,
    }
}

pub fn read_package_version(dir: &Path) -> Option<String> {
    let pkg_path = dir.join("package.json");
    let raw = std::fs::read_to_string(pkg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("version")
        .and_then(|v| v.as_str())
        .map(normalize_version)
}

#[derive(Debug, Clone)]
pub struct DetectedHarness {
    pub install_kind: HarnessInstallKind,
    pub install_path_display: String,
    pub current_version: Option<String>,
    pub git_branch: Option<String>,
    pub git_dirty: bool,
}

pub fn detect_harness_installation(
    workspace_root: &Path,
    custom_path: Option<&str>,
) -> DetectedHarness {
    let mut candidate: Option<PathBuf> = None;

    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.join("package.json").is_file() {
            candidate = Some(p);
        }
    }

    if candidate.is_none() {
        if let Some(sibling) = find_sibling_harness_dir(workspace_root) {
            candidate = Some(sibling);
        } else {
            // Also detect sibling repo even before `dist/cli.js` is built.
            let mut cur = Some(workspace_root);
            while let Some(dir) = cur {
                if let Some(parent) = dir.parent() {
                    let sib = parent.join("SF agent harness");
                    if sib.join("package.json").is_file() {
                        candidate = Some(sib);
                        break;
                    }
                }
                cur = dir.parent();
            }
        }
    }

    if let Some(dir) = candidate {
        let version = read_package_version(&dir);
        let branch = run_command_capture("git", &["rev-parse", "--abbrev-ref", "HEAD"], Some(&dir))
            .ok();
        let dirty = run_command_capture("git", &["status", "--porcelain"], Some(&dir))
            .map(|out| !out.trim().is_empty())
            .unwrap_or(false);

        return DetectedHarness {
            install_path_display: dir.to_string_lossy().into_owned(),
            install_kind: HarnessInstallKind::LocalGitRepo(dir),
            current_version: version,
            git_branch: branch,
            git_dirty: dirty,
        };
    }

    if let Ok(ver_out) = run_command_capture("billes-harness", &["--version"], None) {
        let ver = ver_out
            .split_whitespace()
            .last()
            .map(normalize_version)
            .filter(|v| !v.is_empty());
        return DetectedHarness {
            install_kind: HarnessInstallKind::GlobalNpm,
            install_path_display: "Global PATH (billes-harness)".to_string(),
            current_version: ver,
            git_branch: None,
            git_dirty: false,
        };
    }

    DetectedHarness {
        install_kind: HarnessInstallKind::NotFound,
        install_path_display: "Ikke fundet".to_string(),
        current_version: None,
        git_branch: None,
        git_dirty: false,
    }
}

pub fn parse_github_release_json(val: &serde_json::Value) -> Option<HarnessReleaseInfo> {
    let tag = val.get("tag_name")?.as_str()?.trim().to_string();
    if tag.is_empty() {
        return None;
    }
    let version = normalize_version(&tag);
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&tag)
        .to_string();
    let body = val
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let published_at = val
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Some(HarnessReleaseInfo {
        tag,
        version,
        name,
        body,
        published_at,
        html_url,
    })
}

fn fetch_latest_github_release() -> Result<HarnessReleaseInfo, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(8))
        .build();

    let latest_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    if let Ok(resp) = agent
        .get(&latest_url)
        .set("User-Agent", "billes-ide")
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        let json: serde_json::Value = resp
            .into_json()
            .map_err(|e| format!("Ugyldigt JSON fra GitHub: {e}"))?;
        if let Some(info) = parse_github_release_json(&json) {
            return Ok(info);
        }
    }

    // Fallback to tags endpoint if no formal Release object exists yet.
    let tags_url = format!("https://api.github.com/repos/{GITHUB_REPO}/tags?per_page=1");
    let resp = agent
        .get(&tags_url)
        .set("User-Agent", "billes-ide")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Kunne ikke kontakte GitHub Releases: {e}"))?;
    let json: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Ugyldigt JSON fra GitHub tags: {e}"))?;
    let first = json
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Ingen releases eller tags fundet på GitHub".to_string())?;
    let tag = first
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Tag mangler navn".to_string())?
        .to_string();

    Ok(HarnessReleaseInfo {
        version: normalize_version(&tag),
        name: tag.clone(),
        tag,
        body: String::new(),
        published_at: String::new(),
        html_url: format!("https://github.com/{GITHUB_REPO}/releases"),
    })
}

pub fn check_for_updates_blocking(
    detected: &DetectedHarness,
    channel: HarnessUpdateChannel,
) -> Result<(Option<HarnessReleaseInfo>, bool), String> {
    match channel {
        HarnessUpdateChannel::StableReleases => {
            let release = match fetch_latest_github_release() {
                Ok(r) => r,
                Err(api_err) => {
                    // Fallback to `git ls-remote --tags origin` if local repo exists.
                    if let HarnessInstallKind::LocalGitRepo(dir) = &detected.install_kind {
                        let out = run_command_capture(
                            "git",
                            &["ls-remote", "--tags", "--sort=-v:refname", "origin"],
                            Some(dir),
                        )
                        .map_err(|_| api_err.clone())?;
                        let latest_tag = out
                            .lines()
                            .filter_map(|line| line.split('\t').nth(1))
                            .filter(|r| !r.ends_with("^{}"))
                            .map(|r| r.trim_start_matches("refs/tags/").to_string())
                            .next()
                            .ok_or(api_err)?;
                        HarnessReleaseInfo {
                            version: normalize_version(&latest_tag),
                            name: latest_tag.clone(),
                            tag: latest_tag,
                            body: String::new(),
                            published_at: String::new(),
                            html_url: format!("https://github.com/{GITHUB_REPO}/releases"),
                        }
                    } else {
                        return Err(api_err);
                    }
                }
            };

            let has_update = match detected.current_version.as_deref() {
                Some(cur) => compare_semver(&release.version, cur) == Ordering::Greater,
                None => true,
            };
            Ok((Some(release), has_update))
        }
        HarnessUpdateChannel::MainBranch => {
            let HarnessInstallKind::LocalGitRepo(dir) = &detected.install_kind else {
                return Err("Main-kanal kræver et lokalt Git-repo".to_string());
            };
            let local_head = run_command_capture("git", &["rev-parse", "HEAD"], Some(dir))?;
            let remote_out = run_command_capture(
                "git",
                &["ls-remote", "origin", "refs/heads/main"],
                Some(dir),
            )?;
            let remote_head = remote_out
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            let has_update = !remote_head.is_empty() && remote_head != local_head;
            let short_sha = remote_head.chars().take(7).collect::<String>();
            let info = HarnessReleaseInfo {
                tag: "main".to_string(),
                version: format!("main@{short_sha}"),
                name: format!("origin/main ({short_sha})"),
                body: if has_update {
                    "Nye commits tilgængelige på origin/main.".to_string()
                } else {
                    "Lokal branch er synkroniseret med origin/main.".to_string()
                },
                published_at: String::new(),
                html_url: format!("https://github.com/{GITHUB_REPO}/commits/main"),
            };
            Ok((Some(info), has_update))
        }
    }
}

pub fn default_install_dir(workspace_root: &Path, custom_path: Option<&str>) -> PathBuf {
    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(custom);
    }
    if let Some(parent) = workspace_root.parent() {
        return parent.join("SF agent harness");
    }
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));

    base.unwrap_or_else(|| workspace_root.to_path_buf())
        .join("billes-ide")
        .join("billes-agent-harness")
}

pub fn install_harness_blocking(
    install_dir: &Path,
    channel: HarnessUpdateChannel,
    target_tag: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let mut logs = Vec::new();
    if install_dir.exists() && !install_dir.join("package.json").is_file() {
        let has_entries = std::fs::read_dir(install_dir)
            .map(|mut it| it.next().is_some())
            .unwrap_or(false);
        if has_entries {
            return Err(format!(
                "Mappen {} findes allerede og er ikke tom.",
                install_dir.display()
            ));
        }
    }

    if let Some(parent) = install_dir.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    if !install_dir.join("package.json").is_file() {
        let dir_str = install_dir.to_string_lossy().into_owned();
        logs.push(format!("Kloner Bille Agent Harness til {dir_str}..."));
        run_command_capture("git", &["clone", GITHUB_CLONE_URL, &dir_str], None)?;
    }

    if channel == HarnessUpdateChannel::StableReleases {
        let resolved_tag = target_tag
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| fetch_latest_github_release().ok().map(|r| r.tag));
        if let Some(tag) = resolved_tag {
            logs.push(format!("Tjekker release {tag} ud..."));
            run_command_capture("git", &["checkout", &tag], Some(install_dir))?;
        }
    }

    let npm = npm_program();
    logs.push("Installerer npm-afhængigheder...".to_string());
    run_command_capture(npm, &["install", "--no-audit", "--no-fund"], Some(install_dir))?;

    logs.push("Bygger TypeScript harness (npm run build)...".to_string());
    run_command_capture(npm, &["run", "build"], Some(install_dir))?;

    let ver = read_package_version(install_dir).unwrap_or_else(|| "unknown".to_string());
    logs.push(format!("Bille Agent Harness v{ver} installeret og bygget!"));
    Ok((ver, logs))
}

pub fn apply_harness_update_blocking(
    install_kind: &HarnessInstallKind,
    channel: HarnessUpdateChannel,
    target_tag: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let mut logs = Vec::new();
    match install_kind {
        HarnessInstallKind::LocalGitRepo(dir) => {
            let dirty = run_command_capture("git", &["status", "--porcelain"], Some(dir))?;
            if !dirty.trim().is_empty() {
                return Err(format!(
                    "Lokalt repo ({}) har ucommittede ændringer. Commit eller stash dem før opdatering.",
                    dir.display()
                ));
            }

            logs.push("Henter tags og commits fra origin...".to_string());
            run_command_capture("git", &["fetch", "--tags", "origin"], Some(dir))?;

            match channel {
                HarnessUpdateChannel::StableReleases => {
                    let tag = target_tag
                        .filter(|t| !t.is_empty())
                        .ok_or_else(|| "Ingen release-tag angivet".to_string())?;
                    logs.push(format!("Tjekker release {tag} ud..."));
                    run_command_capture("git", &["checkout", tag], Some(dir))?;
                }
                HarnessUpdateChannel::MainBranch => {
                    logs.push("Tjekker main ud og puller seneste commits...".to_string());
                    run_command_capture("git", &["checkout", "main"], Some(dir))?;
                    run_command_capture("git", &["pull", "--ff-only", "origin", "main"], Some(dir))?;
                }
            }

            let npm = npm_program();
            logs.push("Installerer npm-afhængigheder...".to_string());
            run_command_capture(npm, &["install", "--no-audit", "--no-fund"], Some(dir))?;

            logs.push("Bygger TypeScript harness (npm run build)...".to_string());
            run_command_capture(npm, &["run", "build"], Some(dir))?;

            let new_ver = read_package_version(dir).unwrap_or_else(|| "unknown".to_string());
            logs.push(format!("Opdateret til v{new_ver} og bygget!"));
            Ok((new_ver, logs))
        }
        HarnessInstallKind::GlobalNpm => {
            let npm = npm_program();
            let pkg_spec = match target_tag.filter(|t| !t.is_empty()) {
                Some(tag) => format!("billes-agent-harness@{}", normalize_version(tag)),
                None => "billes-agent-harness@latest".to_string(),
            };
            logs.push(format!("Kører npm install -g {pkg_spec}..."));
            run_command_capture(npm, &["install", "-g", &pkg_spec], None)?;

            let ver = run_command_capture("billes-harness", &["--version"], None)
                .ok()
                .and_then(|s| s.split_whitespace().last().map(normalize_version))
                .unwrap_or_else(|| "latest".to_string());
            logs.push(format!("Global CLI opdateret til v{ver}."));
            Ok((ver, logs))
        }
        HarnessInstallKind::NotFound => Err(
            "Ingen Bille Agent Harness installation fundet. Angiv sti under Config & Sandbox."
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert_eq!(compare_semver("v0.1.11", "0.1.10"), Ordering::Greater);
        assert_eq!(compare_semver("v0.1.10", "v0.1.10"), Ordering::Equal);
        assert_eq!(compare_semver("0.1.9", "v0.1.10"), Ordering::Less);
        assert_eq!(compare_semver("0.2.0", "0.1.99"), Ordering::Greater);
        assert_eq!(compare_semver("0.1.10", "0.1.10-rc1"), Ordering::Greater);
    }

    #[test]
    fn parses_github_release_payload() {
        let json = serde_json::json!({
            "tag_name": "v0.1.11",
            "name": "v0.1.11 - Factory Polish",
            "body": "- Added streaming\n- Fixed bug",
            "published_at": "2026-12-29T20:00:00Z",
            "html_url": "https://github.com/Andreasb95/billes-agent-harness/releases/tag/v0.1.11"
        });
        let parsed = parse_github_release_json(&json).expect("should parse release");
        assert_eq!(parsed.tag, "v0.1.11");
        assert_eq!(parsed.version, "0.1.11");
        assert_eq!(parsed.name, "v0.1.11 - Factory Polish");
        assert!(parsed.body.contains("Added streaming"));
    }

    #[test]
    fn default_install_dir_prefers_custom_then_sibling() {
        let ws = PathBuf::from("C:/dev/my-sf-project");
        assert_eq!(
            default_install_dir(&ws, Some("D:/tools/harness")),
            PathBuf::from("D:/tools/harness")
        );
        assert_eq!(
            default_install_dir(&ws, None),
            PathBuf::from("C:/dev/SF agent harness")
        );
    }
}
