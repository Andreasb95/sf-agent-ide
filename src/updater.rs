use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::Deserialize;

use crate::harness_bridge::BridgeEvent;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_GITHUB_REPO: &str = "billes-ide/sf-agent-ide";

#[derive(Clone, Debug)]
pub struct UpdateCheckOutcome {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct StagedUpdate {
    pub version_tag: String,
    pub staged_binary: PathBuf,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseApi {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAssetApi>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GitHubAssetApi {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// Normalizes a GitHub repository input such as
/// `https://github.com/owner/repo.git` or `owner/repo` into `owner/repo`.
pub fn normalize_repo_slug(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let without_prefix = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("git@github.com:"))
        .unwrap_or(trimmed);
    let clean = without_prefix
        .strip_suffix(".git")
        .unwrap_or(without_prefix)
        .trim_matches('/');
    let mut parts = clean.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// Parses a version tag like `v0.2.1` or `0.2.1-beta.1` into `(major, minor, patch, prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, String)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (s, String::new()),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut nums = core.split('.');
    let major: u64 = nums.next()?.parse().ok()?;
    let minor: u64 = nums.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = nums.next().unwrap_or("0").parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// Returns `true` when `candidate` is strictly newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    let cur_core = (cur.0, cur.1, cur.2);
    let cand_core = (cand.0, cand.1, cand.2);
    if cand_core != cur_core {
        return cand_core > cur_core;
    }
    // Same major.minor.patch: stable release (empty prerelease) > prerelease.
    match (cur.3.is_empty(), cand.3.is_empty()) {
        (false, true) => true,
        (true, false) => false,
        (true, true) => false,
        (false, false) => cand.3 > cur.3,
    }
}

/// Selects the best downloadable binary/archive asset for the current OS.
pub fn select_platform_asset(assets: &[GitHubAssetApi]) -> Option<&GitHubAssetApi> {
    if assets.is_empty() {
        return None;
    }
    if cfg!(target_os = "windows") {
        // 1. Direct .exe matching known names
        if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && (n.contains("sf-agent-ide") || n.contains("billes"))
        }) {
            return Some(a);
        }
        // 2. Any .exe
        if let Some(a) = assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".exe")) {
            return Some(a);
        }
        // 3. Windows .zip archive
        if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".zip") && (n.contains("win") || n.contains("x64") || n.contains("billes") || n.contains("sf-agent-ide"))
        }) {
            return Some(a);
        }
    } else if cfg!(target_os = "macos") {
        if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.contains("macos") || n.contains("darwin") || n.ends_with(".dmg") || n.ends_with(".tar.gz")
        }) {
            return Some(a);
        }
    } else if let Some(a) = assets.iter().find(|a| {
        let n = a.name.to_ascii_lowercase();
        n.contains("linux") || n.ends_with(".appimage") || n.ends_with(".tar.gz")
    }) {
        return Some(a);
    }
    assets.first()
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}

/// Queries GitHub Releases `/repos/{owner}/{repo}/releases/latest`.
pub fn check_github_release(repo_input: &str) -> Result<UpdateCheckOutcome, String> {
    let slug = normalize_repo_slug(repo_input)
        .ok_or_else(|| format!("Invalid GitHub repository '{repo_input}'. Expected 'owner/repo'."))?;
    let url = format!("https://api.github.com/repos/{slug}/releases/latest");
    let agent = http_agent();
    let resp = agent
        .get(&url)
        .set("User-Agent", &format!("billes-ide/{CURRENT_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .call();

    let release: GitHubReleaseApi = match resp {
        Ok(r) => r
            .into_json()
            .map_err(|e| format!("Failed to parse GitHub release JSON: {e}"))?,
        Err(ureq::Error::Status(404, _)) => {
            return Err(format!("No published releases found for GitHub repo '{slug}'."));
        }
        Err(ureq::Error::Status(403, _)) => {
            return Err("GitHub API rate limit reached (403). Try again later.".to_string());
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            return Err(format!("GitHub API error HTTP {code}: {body}"));
        }
        Err(e) => {
            return Err(format!("Network error checking GitHub releases: {e}"));
        }
    };

    let latest_version = release.tag_name.trim().to_string();
    let update_available = !release.prerelease && is_newer_version(CURRENT_VERSION, &latest_version);
    let asset = select_platform_asset(&release.assets);

    Ok(UpdateCheckOutcome {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest_version.clone(),
        update_available,
        release_name: release
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| latest_version.clone()),
        release_notes: release.body.unwrap_or_default(),
        html_url: release.html_url,
        published_at: release.published_at.unwrap_or_default(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
    })
}

pub fn spawn_check_for_updates(tx: Sender<BridgeEvent>, repo: String, silent_on_error: bool) {
    std::thread::spawn(move || {
        let result = check_github_release(&repo);
        let _ = tx.send(BridgeEvent::UpdateCheckFinished {
            silent_on_error,
            result,
        });
    });
}

pub fn spawn_download_update(
    tx: Sender<BridgeEvent>,
    asset_url: String,
    asset_name: String,
    version_tag: String,
) {
    std::thread::spawn(move || {
        let res = download_and_stage_asset(&tx, &asset_url, &asset_name, &version_tag);
        let _ = tx.send(BridgeEvent::UpdateDownloadFinished(res));
    });
}

fn download_and_stage_asset(
    tx: &Sender<BridgeEvent>,
    asset_url: &str,
    asset_name: &str,
    version_tag: &str,
) -> Result<StagedUpdate, String> {
    let stage_dir = std::env::temp_dir().join("billes-ide-update");
    fs::create_dir_all(&stage_dir)
        .map_err(|e| format!("Failed to create staging directory: {e}"))?;

    let safe_name = Path::new(asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sf-agent-ide-update.bin");
    let download_path = stage_dir.join(safe_name);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .build();

    let resp = agent
        .get(asset_url)
        .set("User-Agent", &format!("billes-ide/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Failed to download update asset: {e}"))?;

    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());

    let mut reader = resp.into_reader();
    let mut file = fs::File::create(&download_path)
        .map_err(|e| format!("Failed to create downloaded file: {e}"))?;

    let mut buf = [0u8; 32 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Error reading update stream: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Error writing update file: {e}"))?;
        downloaded += n as u64;
        if downloaded - last_reported >= 128 * 1024 || total.is_some_and(|t| downloaded >= t) {
            last_reported = downloaded;
            let _ = tx.send(BridgeEvent::UpdateDownloadProgress { downloaded, total });
        }
    }
    file.flush()
        .map_err(|e| format!("Failed to flush update file: {e}"))?;

    let staged_binary = if safe_name.to_ascii_lowercase().ends_with(".zip") {
        extract_binary_from_zip(&download_path, &stage_dir)?
    } else {
        download_path
    };

    {
        use std::io::Read;
        let mut f = fs::File::open(&staged_binary)
            .map_err(|e| format!("Failed to open staged update binary: {e}"))?;
        let mut header = vec![0u8; 4096];
        let n = f.read(&mut header).unwrap_or(0);
        header.truncate(n);
        validate_downloaded_binary_header(&header)?;
    }

    Ok(StagedUpdate {
        version_tag: version_tag.to_string(),
        staged_binary,
    })
}

#[cfg(target_os = "windows")]
fn extract_binary_from_zip(zip_path: &Path, stage_dir: &Path) -> Result<PathBuf, String> {
    let extract_dir = stage_dir.join("extracted");
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(&extract_dir);
    }
    fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("Failed to create extract directory: {e}"))?;

    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                zip_path.display().to_string().replace('\'', "''"),
                extract_dir.display().to_string().replace('\'', "''")
            ),
        ])
        .status()
        .map_err(|e| format!("Failed to run Expand-Archive: {e}"))?;

    if !status.success() {
        return Err("Failed to extract update zip archive.".to_string());
    }

    find_exe_recursive(&extract_dir)
        .ok_or_else(|| "No .exe binary found inside downloaded zip archive.".to_string())
}

#[cfg(not(target_os = "windows"))]
fn extract_binary_from_zip(zip_path: &Path, stage_dir: &Path) -> Result<PathBuf, String> {
    let extract_dir = stage_dir.join("extracted");
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(&extract_dir);
    }
    fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("Failed to create extract directory: {e}"))?;

    let status = Command::new("unzip")
        .arg("-o")
        .arg(zip_path)
        .arg("-d")
        .arg(&extract_dir)
        .status()
        .map_err(|e| format!("Failed to run unzip: {e}"))?;
    if !status.success() {
        return Err("Failed to extract update zip archive.".to_string());
    }
    let candidate = extract_dir.join("sf-agent-ide");
    if candidate.exists() {
        return Ok(candidate);
    }
    Err("No sf-agent-ide binary found inside downloaded zip archive.".to_string())
}

#[cfg(target_os = "windows")]
fn find_exe_recursive(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut fallback = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_exe_recursive(&p) {
                return Some(found);
            }
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".exe") {
                if lower.contains("sf-agent-ide") || lower.contains("billes") {
                    return Some(p);
                }
                if fallback.is_none() {
                    fallback = Some(p);
                }
            }
        }
    }
    fallback
}

/// Spawns a detached updater helper that waits for the current process to exit,
/// replaces the running executable with `staged.staged_binary`, and relaunches the IDE.
pub fn launch_updater_and_prepare_exit(staged: &StagedUpdate) -> Result<(), String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot locate current IDE executable: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        let stage_dir = std::env::temp_dir().join("billes-ide-update");
        fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("Failed to access staging directory: {e}"))?;
        let script_path = stage_dir.join("apply-update.ps1");

        let pid = std::process::id();
        let src_escaped = staged.staged_binary.display().to_string().replace('\'', "''");
        let dst_escaped = current_exe.display().to_string().replace('\'', "''");
        let bak_escaped = format!("{dst_escaped}.bak");

        let script = format!(
            r#"param([int]$OldPid)
$ErrorActionPreference = 'Stop'
for ($i = 0; $i -lt 60; $i++) {{
    if (-not (Get-Process -Id $OldPid -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 250
}}
$src = '{src_escaped}'
$dst = '{dst_escaped}'
$bak = '{bak_escaped}'
if (Test-Path $dst) {{
    try {{ Copy-Item -Path $dst -Destination $bak -Force }} catch {{}}
}}
$copied = $false
for ($i = 0; $i -lt 20; $i++) {{
    try {{
        Copy-Item -Path $src -Destination $dst -Force
        $copied = $true
        break
    }} catch {{
        Start-Sleep -Milliseconds 250
    }}
}}
if ($copied) {{
    Start-Process -FilePath $dst
}}
"#
        );

        fs::write(&script_path, script)
            .map_err(|e| format!("Failed to write updater script: {e}"))?;

        Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &script_path.display().to_string(),
                "-OldPid",
                &pid.to_string(),
            ])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("Failed to spawn updater script: {e}"))?;

        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&staged.staged_binary)
            .map_err(|e| format!("Failed to stat staged binary: {e}"))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&staged.staged_binary, perms)
            .map_err(|e| format!("Failed to mark binary executable: {e}"))?;

        let backup = current_exe.with_extension("bak");
        let _ = fs::rename(&current_exe, &backup);
        fs::copy(&staged.staged_binary, &current_exe)
            .map_err(|e| format!("Failed to replace executable: {e}"))?;

        Command::new(&current_exe)
            .spawn()
            .map_err(|e| format!("Failed to relaunch IDE: {e}"))?;

        Ok(())
    }
}

pub fn validate_downloaded_binary_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4096 {
        return Err("Downloaded binary is unexpectedly small (< 4 KB)".to_string());
    }
    let is_pe = bytes.starts_with(b"MZ");
    let is_elf = bytes.starts_with(b"\x7fELF");
    let is_macho = bytes.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
        || bytes.starts_with(&[0xCA, 0xFE, 0xBA, 0xBE]);
    let is_zip = bytes.starts_with(b"PK\x03\x04");
    if !(is_pe || is_elf || is_macho || is_zip) {
        return Err("Downloaded payload failed executable/archive magic-header check".to_string());
    }
    Ok(())
}

pub fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if bytes as f64 >= KB {
        format!("{:.0} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("v0.1.0"), Some((0, 1, 0, String::new())));
        assert_eq!(parse_semver("1.2.3-rc.1"), Some((1, 2, 3, "rc.1".to_string())));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "1.0.0"));
        assert!(is_newer_version("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.2.0", "0.2.0-beta.1"));
    }

    #[test]
    fn repo_slug_normalization() {
        assert_eq!(
            normalize_repo_slug("https://github.com/acme/sf-agent-ide.git"),
            Some("acme/sf-agent-ide".to_string())
        );
        assert_eq!(
            normalize_repo_slug("acme/sf-agent-ide/"),
            Some("acme/sf-agent-ide".to_string())
        );
        assert_eq!(normalize_repo_slug("invalid"), None);
    }

    #[test]
    fn platform_asset_selection() {
        let assets = vec![
            GitHubAssetApi {
                name: "source.tar.gz".to_string(),
                browser_download_url: "https://example.com/source.tar.gz".to_string(),
                size: 100,
            },
            GitHubAssetApi {
                name: "sf-agent-ide.exe".to_string(),
                browser_download_url: "https://example.com/sf-agent-ide.exe".to_string(),
                size: 200,
            },
        ];
        let picked = select_platform_asset(&assets).unwrap();
        if cfg!(target_os = "windows") {
            assert_eq!(picked.name, "sf-agent-ide.exe");
        }
    }

    #[test]
    fn validates_executable_magic_headers() {
        let mut fake_pe = vec![0u8; 8192];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        assert!(validate_downloaded_binary_header(&fake_pe).is_ok());
        assert!(validate_downloaded_binary_header(b"MZ").is_err());
        assert!(validate_downloaded_binary_header(&vec![0u8; 8192]).is_err());
    }
}
