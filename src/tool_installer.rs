use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    SalesforceCli,
    Git,
    NodeJs,
    Java,
    BillesHarness,
}

impl ToolKind {
    pub const ALL: [ToolKind; 5] = [
        ToolKind::SalesforceCli,
        ToolKind::Git,
        ToolKind::BillesHarness,
        ToolKind::NodeJs,
        ToolKind::Java,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::SalesforceCli => "sf-cli",
            Self::Git => "git",
            Self::BillesHarness => "billes-harness",
            Self::NodeJs => "nodejs",
            Self::Java => "java",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SalesforceCli => "Salesforce CLI (sf)",
            Self::Git => "Git",
            Self::BillesHarness => "Bille's Agent Harness",
            Self::NodeJs => "Node.js (LTS)",
            Self::Java => "Java Runtime (JDK 21)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SalesforceCli => "Required for Salesforce org login, SOQL, tests, and deploy",
            Self::Git => "Required for source control, branches, and Git Cockpit",
            Self::BillesHarness => "Required for AI Agent & Software Factory workflows",
            Self::NodeJs => "Required for LWC Jest/Prettier and npm-based tools",
            Self::Java => "Optional: enables Apex Jorje Language Server diagnostics",
        }
    }

    pub fn required(self) -> bool {
        matches!(self, Self::SalesforceCli | Self::Git | Self::BillesHarness)
    }

    #[cfg(target_os = "windows")]
    fn winget_id(self) -> Option<&'static str> {
        match self {
            Self::SalesforceCli => Some("Salesforce.CLI"),
            Self::Git => Some("Git.Git"),
            Self::NodeJs => Some("OpenJS.NodeJS.LTS"),
            Self::Java => Some("EclipseAdoptium.Temurin.21.JDK"),
            Self::BillesHarness => None,
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn brew_formula(self) -> Option<&'static str> {
        match self {
            Self::SalesforceCli => Some("salesforce-cli"),
            Self::Git => Some("git"),
            Self::NodeJs => Some("node"),
            Self::Java => Some("openjdk@21"),
            Self::BillesHarness => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolStatus {
    pub kind: ToolKind,
    pub installed: bool,
    pub detail: String,
}

pub fn billes_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".billes-ide"))
}

pub fn private_tools_bin_dir() -> Option<PathBuf> {
    billes_home_dir().map(|h| h.join("tools").join("bin"))
}

fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = &mut cmd;
    cmd
}

fn command_version(program: &str, args: &[&str]) -> Option<String> {
    let out = hidden_command(program).args(args).output().ok()?;
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let first = stdout.lines().next().unwrap_or("").trim().to_string();
        if !first.is_empty() {
            return Some(first);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first_err = stderr.lines().next().unwrap_or("").trim().to_string();
        return Some(if first_err.is_empty() {
            "installed".to_string()
        } else {
            first_err
        });
    }
    None
}

fn known_tool_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(bin) = private_tools_bin_dir() {
        dirs.push(bin);
    }
    #[cfg(target_os = "windows")]
    {
        dirs.push(PathBuf::from(r"C:\Program Files\sf\bin"));
        dirs.push(PathBuf::from(r"C:\Program Files (x86)\sf\bin"));
        dirs.push(PathBuf::from(r"C:\Program Files\Git\cmd"));
        dirs.push(PathBuf::from(r"C:\Program Files\nodejs"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let l = PathBuf::from(&local);
            dirs.push(l.join("sf").join("bin"));
            dirs.push(l.join("Microsoft").join("WinGet").join("Links"));
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".npm-global").join("bin"));
        }
    }
    dirs
}

/// Prepends `~/.billes-ide/tools/bin` and standard tool install directories to `PATH`
/// so newly installed tools work immediately without restarting the PC or IDE.
pub fn inject_private_tools_into_path() {
    if let Some(bin) = private_tools_bin_dir() {
        let _ = std::fs::create_dir_all(&bin);
    }

    let current = std::env::var_os("PATH").unwrap_or_default();
    let mut merged: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for dir in known_tool_dirs()
        .into_iter()
        .chain(std::env::split_paths(&current))
    {
        if dir.as_os_str().is_empty() || !dir.exists() {
            continue;
        }
        let key = dir.to_string_lossy().to_lowercase();
        if seen.insert(key) {
            merged.push(dir);
        }
    }

    if let Ok(joined) = std::env::join_paths(merged) {
        // SAFETY: Called on startup or from controlled UI setup refresh before spawning child processes.
        unsafe {
            std::env::set_var("PATH", joined);
        }
    }
}

/// Refreshes the running process's `PATH` from OS environment registry (Windows) + known tool dirs.
pub fn refresh_process_path_from_system() {
    #[cfg(target_os = "windows")]
    {
        let mut extra_paths: Vec<PathBuf> = Vec::new();
        for key in [
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            r"HKCU\Environment",
        ] {
            if let Ok(out) = hidden_command("reg")
                .args(["query", key, "/v", "Path"])
                .output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some(idx) = line.find("REG_EXPAND_SZ").or_else(|| line.find("REG_SZ")) {
                        let rest = &line[idx..];
                        let val = rest.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
                        if !val.is_empty() {
                            for p in std::env::split_paths(&val) {
                                extra_paths.push(p);
                            }
                        }
                    }
                }
            }
        }
        if !extra_paths.is_empty() {
            let current = std::env::var_os("PATH").unwrap_or_default();
            let mut merged = Vec::new();
            let mut seen = HashSet::new();
            for dir in extra_paths
                .into_iter()
                .chain(std::env::split_paths(&current))
            {
                if dir.as_os_str().is_empty() || !dir.exists() {
                    continue;
                }
                let key = dir.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    merged.push(dir);
                }
            }
            if let Ok(joined) = std::env::join_paths(merged) {
                unsafe {
                    std::env::set_var("PATH", joined);
                }
            }
        }
    }
    inject_private_tools_into_path();
}

pub fn check_essential_tools(workspace_root: &Path) -> Vec<ToolStatus> {
    let mut out = Vec::new();

    // 1. Salesforce CLI
    let sf = crate::harness_bridge::resolve_sf_program();
    out.push(ToolStatus {
        kind: ToolKind::SalesforceCli,
        installed: sf.is_some(),
        detail: sf
            .map(|p| format!("Found at {}", p.display()))
            .unwrap_or_else(|| "Not installed".to_string()),
    });

    // 2. Git
    let git = command_version("git", &["--version"]);
    out.push(ToolStatus {
        kind: ToolKind::Git,
        installed: git.is_some(),
        detail: git.unwrap_or_else(|| "Not installed".to_string()),
    });

    // 3. Bille's Agent Harness
    let harness_local = crate::harness_bridge::find_sibling_harness_dir(workspace_root);
    let harness_global = command_version("billes-agent-harness", &["--version"]);
    let harness_private = billes_home_dir()
        .map(|h| h.join("tools").join("billes-agent-harness").join("dist").join("cli.js"))
        .filter(|p| p.exists());
    let (harness_ok, harness_detail) = if let Some(dir) = harness_local {
        (true, format!("Local repo at {}", dir.display()))
    } else if let Some(ver) = harness_global {
        (true, format!("Global CLI ({ver})"))
    } else if let Some(p) = harness_private {
        (true, format!("Private install at {}", p.display()))
    } else {
        (false, "Not installed".to_string())
    };
    out.push(ToolStatus {
        kind: ToolKind::BillesHarness,
        installed: harness_ok,
        detail: harness_detail,
    });

    // 4. Node.js
    let node = command_version("node", &["--version"]);
    out.push(ToolStatus {
        kind: ToolKind::NodeJs,
        installed: node.is_some(),
        detail: node.unwrap_or_else(|| "Not installed".to_string()),
    });

    // 5. Java
    let java = command_version("java", &["-version"]);
    out.push(ToolStatus {
        kind: ToolKind::Java,
        installed: java.is_some(),
        detail: java.unwrap_or_else(|| "Not installed (optional)".to_string()),
    });

    out
}

pub fn has_missing_required_tools(statuses: &[ToolStatus]) -> bool {
    statuses.iter().any(|s| s.kind.required() && !s.installed)
}

/// Installs a missing tool silently without requiring the user to open a terminal.
pub fn install_tool_non_interactive(kind: ToolKind) -> Result<String, String> {
    if kind == ToolKind::BillesHarness {
        return install_harness_silent();
    }

    #[cfg(target_os = "windows")]
    {
        let id = kind
            .winget_id()
            .ok_or_else(|| format!("No Windows package ID for {}", kind.label()))?;

        // Check if winget is available
        if command_version("winget", &["--version"]).is_none() {
            // Fallback to npm for Salesforce CLI if node/npm is available
            if kind == ToolKind::SalesforceCli && command_version("npm", &["--version"]).is_some() {
                return install_npm_global("@salesforce/cli", kind.label());
            }
            return Err(
                "Windows App Installer (winget) is not available on this system.".to_string(),
            );
        }

        let out = hidden_command("winget")
            .args([
                "install",
                "--id",
                id,
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ])
            .output()
            .map_err(|e| format!("Failed to launch winget: {e}"))?;

        refresh_process_path_from_system();

        if out.status.success() {
            Ok(format!("{} installed successfully.", kind.label()))
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let msg = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else {
                stdout.lines().last().unwrap_or("winget install failed").trim().to_string()
            };
            // winget returns a non-zero code if already installed & no newer version
            if msg.to_lowercase().contains("already installed") {
                Ok(format!("{} is already installed.", kind.label()))
            } else {
                Err(format!("Failed to install {}: {msg}", kind.label()))
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let formula = kind
            .brew_formula()
            .ok_or_else(|| format!("No Homebrew formula for {}", kind.label()))?;

        if command_version("brew", &["--version"]).is_none() {
            if kind == ToolKind::SalesforceCli && command_version("npm", &["--version"]).is_some() {
                return install_npm_global("@salesforce/cli", kind.label());
            }
            return Err("Homebrew (brew) is not installed.".to_string());
        }

        let out = hidden_command("brew")
            .args(["install", formula])
            .output()
            .map_err(|e| format!("Failed to launch brew: {e}"))?;

        refresh_process_path_from_system();

        if out.status.success() {
            Ok(format!("{} installed successfully.", kind.label()))
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(format!("Failed to install {}: {}", kind.label(), stderr.trim()))
        }
    }
}

fn install_npm_global(package: &str, label: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    let out = hidden_command("cmd")
        .args(["/C", "npm", "install", "-g", package])
        .output()
        .map_err(|e| format!("Failed to run npm: {e}"))?;
    #[cfg(not(target_os = "windows"))]
    let out = hidden_command("npm")
        .args(["install", "-g", package])
        .output()
        .map_err(|e| format!("Failed to run npm: {e}"))?;

    refresh_process_path_from_system();
    if out.status.success() {
        Ok(format!("{label} installed via npm."))
    } else {
        Err(format!(
            "npm install failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn install_harness_silent() -> Result<String, String> {
    // Prefer npm global install if npm is available
    if command_version("npm", &["--version"]).is_some()
        && let Ok(msg) = install_npm_global("billes-agent-harness", "Bille's Agent Harness")
    {
        return Ok(msg);
    }

    // Fallback: clone into ~/.billes-ide/tools/billes-agent-harness if git is available
    let home = billes_home_dir().ok_or_else(|| "Could not resolve home directory".to_string())?;
    let target = home.join("tools").join("billes-agent-harness");
    if target.exists() {
        let out = hidden_command("git")
            .args(["-C", &target.to_string_lossy(), "pull", "--ff-only"])
            .output()
            .map_err(|e| format!("git pull failed: {e}"))?;
        if out.status.success() {
            return Ok("Bille's Agent Harness updated in private tools folder.".to_string());
        }
    }
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let out = hidden_command("git")
        .args([
            "clone",
            "https://github.com/Andreasb95/billes-agent-harness.git",
            &target.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("git clone failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Could not install Bille's Agent Harness: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if command_version("npm", &["--version"]).is_some() {
        #[cfg(target_os = "windows")]
        let _ = hidden_command("cmd")
            .args(["/C", "npm", "install", "--omit=dev"])
            .current_dir(&target)
            .output();
        #[cfg(not(target_os = "windows"))]
        let _ = hidden_command("npm")
            .args(["install", "--omit=dev"])
            .current_dir(&target)
            .output();
    }
    Ok("Bille's Agent Harness installed into ~/.billes-ide/tools/.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tools_dir_resolves() {
        assert!(private_tools_bin_dir().is_some());
    }

    #[test]
    fn check_essential_tools_returns_all_five_without_panicking() {
        let statuses = check_essential_tools(Path::new("."));
        assert_eq!(statuses.len(), ToolKind::ALL.len());
    }
}
