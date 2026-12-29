use crate::harness_bridge::sf_command;
use regex::Regex;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct NavTarget {
    pub rel_path: String,
    pub line: usize,
    pub label: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct PrettierStatus {
    pub has_prettier: bool,
    pub has_prettier_apex: bool,
    pub has_prettierrc: bool,
    pub has_prettierignore: bool,
    pub ast_server_running: bool,
}

static PRETTIER_AST_SERVER: OnceLock<Mutex<Option<Child>>> = OnceLock::new();

fn ast_server_slot() -> &'static Mutex<Option<Child>> {
    PRETTIER_AST_SERVER.get_or_init(|| Mutex::new(None))
}

pub fn is_ast_server_running() -> bool {
    if let Ok(mut guard) = ast_server_slot().lock()
        && let Some(child) = guard.as_mut() {
            if let Ok(None) = child.try_wait() {
                return true;
            }
            *guard = None;
        }
    false
}

pub fn toggle_prettier_ast_server(root: &Path) -> Result<bool, String> {
    if let Ok(mut guard) = ast_server_slot().lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(false);
        }
        let mut cmd = npm_npx_command("npx", root);
        cmd.args(["prettier-plugin-apex", "start-apex-server"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start Prettier Apex HTTP AST server: {e}"))?;
        *guard = Some(child);
        return Ok(true);
    }
    Err("Failed to lock Prettier AST server state".to_string())
}

fn npm_npx_command(bin: &str, root: &Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", bin]).current_dir(root).creation_flags(0x0800_0000);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new(bin);
        cmd.current_dir(root);
        cmd
    }
}

pub fn inspect_prettier_status(root: &Path) -> PrettierStatus {
    let pkg_json = fs::read_to_string(root.join("package.json")).unwrap_or_default();
    let has_prettier = root.join("node_modules/prettier").exists() || pkg_json.contains("\"prettier\"");
    let has_prettier_apex =
        root.join("node_modules/prettier-plugin-apex").exists() || pkg_json.contains("prettier-plugin-apex");
    let has_prettierrc = root.join(".prettierrc").exists()
        || root.join(".prettierrc.json").exists()
        || root.join(".prettierrc.js").exists();
    let has_prettierignore = root.join(".prettierignore").exists();
    PrettierStatus {
        has_prettier,
        has_prettier_apex,
        has_prettierrc,
        has_prettierignore,
        ast_server_running: is_ast_server_running(),
    }
}

pub fn write_recommended_prettier_configs(root: &Path) -> Result<String, String> {
    let prettierrc_path = root.join(".prettierrc");
    if !prettierrc_path.exists() {
        let content = serde_json::json!({
            "trailingComma": "none",
            "plugins": ["prettier-plugin-apex"],
            "overrides": [
                {
                    "files": "*.cls",
                    "options": { "parser": "apex", "tabWidth": 4 }
                },
                {
                    "files": "*.trigger",
                    "options": { "parser": "apex", "tabWidth": 4 }
                },
                {
                    "files": "*.apex",
                    "options": { "parser": "apex", "tabWidth": 4 }
                }
            ]
        });
        fs::write(&prettierrc_path, serde_json::to_string_pretty(&content).unwrap())
            .map_err(|e| e.to_string())?;
    }
    let ignore_path = root.join(".prettierignore");
    if !ignore_path.exists() {
        fs::write(&ignore_path, "node_modules/\n.sfdx/\n.sf/\ncoverage/\n")
            .map_err(|e| e.to_string())?;
    }
    Ok("Created recommended .prettierrc and .prettierignore.".to_string())
}

pub fn install_prettier_apex(root: &Path, global: bool) -> Result<String, String> {
    let mut cmd = npm_npx_command("npm", root);
    if global {
        cmd.args(["install", "-g", "prettier", "prettier-plugin-apex"]);
    } else {
        cmd.args(["install", "--save-dev", "prettier", "prettier-plugin-apex"]);
    }
    let out = cmd.output().map_err(|e| format!("npm install failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        Ok(format!("Installed prettier + prettier-plugin-apex.\n{stdout}"))
    } else {
        Err(format!("{stderr}\n{stdout}"))
    }
}

pub fn format_apex_with_prettier(root: &Path, rel_path: &str, source: &str) -> Result<String, String> {
    let mut cmd = npm_npx_command("npx", root);
    cmd.args([
        "prettier",
        "--stdin-filepath",
        rel_path,
        "--plugin",
        "prettier-plugin-apex",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch Prettier Apex: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(source.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn run_prettier_workspace(root: &Path, write: bool) -> Result<String, String> {
    let flag = if write { "--write" } else { "--check" };
    let mut cmd = npm_npx_command("npx", root);
    cmd.args(["prettier", flag, "**/*.{cls,trigger,apex}"]);
    let out = cmd.output().map_err(|e| format!("Prettier run failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{stdout}\n{stderr}").trim().to_string();
    if out.status.success() {
        Ok(combined)
    } else {
        Err(combined)
    }
}

/// Companion switcher for LWC bundles (`.html`, `.js`, `.ts`, `.css`, `.js-meta.xml`).
pub fn list_lwc_companions(root: &Path, rel_path: &str) -> Vec<(String, String, bool)> {
    let norm = rel_path.replace('\\', "/");
    let Some(parent) = Path::new(&norm).parent() else {
        return Vec::new();
    };
    if !norm.to_ascii_lowercase().contains("/lwc/") {
        return Vec::new();
    }
    let bundle_name = parent
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("component");
    let candidates = [
        ("HTML", format!("{}/{bundle_name}.html", parent.to_string_lossy().replace('\\', "/"))),
        ("JS", format!("{}/{bundle_name}.js", parent.to_string_lossy().replace('\\', "/"))),
        ("TS", format!("{}/{bundle_name}.ts", parent.to_string_lossy().replace('\\', "/"))),
        ("CSS", format!("{}/{bundle_name}.css", parent.to_string_lossy().replace('\\', "/"))),
        ("Meta XML", format!("{}/{bundle_name}.js-meta.xml", parent.to_string_lossy().replace('\\', "/"))),
    ];
    candidates
        .into_iter()
        .map(|(label, p)| {
            let exists = root.join(&p).exists();
            (label.to_string(), p, exists)
        })
        .collect()
}

pub fn create_lwc_css_boilerplate(root: &Path, rel_path: &str) -> Result<String, String> {
    let norm = rel_path.replace('\\', "/");
    let parent = Path::new(&norm)
        .parent()
        .ok_or_else(|| "Invalid LWC path".to_string())?;
    let bundle_name = parent
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid LWC bundle folder".to_string())?;
    let css_rel = format!(
        "{}/{bundle_name}.css",
        parent.to_string_lossy().replace('\\', "/")
    );
    let abs = root.join(&css_rel);
    if !abs.exists() {
        fs::write(&abs, ":host {\n    display: block;\n}\n").map_err(|e| e.to_string())?;
    }
    Ok(css_rel)
}

pub fn enable_lwc_preview_in_scratch_def(root: &Path) -> Result<String, String> {
    let path = root.join("config").join("project-scratch-def.json");
    if !path.exists() {
        return Err("Could not find config/project-scratch-def.json".to_string());
    }
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut json: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON in scratch-def: {e}"))?;
    let settings = json
        .as_object_mut()
        .ok_or_else(|| "Expected JSON object".to_string())?
        .entry("settings")
        .or_insert_with(|| serde_json::json!({}));
    if let Some(obj) = settings.as_object_mut() {
        let lwc_settings = obj
            .entry("lightningExperienceSettings")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(lwc_obj) = lwc_settings.as_object_mut() {
            lwc_obj.insert("enableLightningPreviewPref".to_string(), serde_json::json!(true));
        }
    }
    fs::write(&path, serde_json::to_string_pretty(&json).unwrap()).map_err(|e| e.to_string())?;
    Ok("Enabled `enableLightningPreviewPref: true` in config/project-scratch-def.json.".to_string())
}

pub fn scaffold_lwc_mock_data(root: &Path, lwc_rel_path: &str) -> Result<String, String> {
    let norm = lwc_rel_path.replace('\\', "/");
    let parent = Path::new(&norm)
        .parent()
        .ok_or_else(|| "Select an LWC file first.".to_string())?;
    let mock_rel = format!(
        "{}/mockData.json",
        parent.to_string_lossy().replace('\\', "/")
    );
    let mock = serde_json::json!({
        "recordId": "001000000000001AAA",
        "records": [
            { "Id": "001000000000001AAA", "Name": "Acme Corp", "Industry": "Technology" }
        ]
    });
    fs::write(root.join(&mock_rel), serde_json::to_string_pretty(&mock).unwrap())
        .map_err(|e| e.to_string())?;
    Ok(mock_rel)
}

pub fn launch_lwc_preview(root: &Path, org: &str, lwc_name: &str) -> Result<String, String> {
    let mut args = vec![
        "lightning".to_string(),
        "dev".to_string(),
        "component".to_string(),
        "--name".to_string(),
        format!("c/{lwc_name}"),
    ];
    if !org.trim().is_empty() && org != "No Org" {
        args.push("--target-org".to_string());
        args.push(org.trim().to_string());
    }
    let mut cmd = sf_command();
    cmd.args(&args)
        .current_dir(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map_err(|e| format!("Failed to start LWC Live Preview (`sf lightning dev component`): {e}"))?;
    Ok(format!("Started LWC Live Preview for `c/{lwc_name}`."))
}

/// F12 Go to Definition across LWC HTML/JS and Apex classes.
pub fn resolve_lwc_or_apex_definition(
    root: &Path,
    current_rel_path: &str,
    line_text: &str,
    symbol_at_cursor: &str,
) -> Option<NavTarget> {
    let lower = current_rel_path.to_ascii_lowercase();
    let trimmed_line = line_text.trim();

    // 1. LWC HTML -> <c-my-component>
    if lower.ends_with(".html") {
        let tag_re = Regex::new(r"<c-([a-z0-9-]+)").ok()?;
        for cap in tag_re.captures_iter(line_text) {
            if let Some(kebab) = cap.get(1) {
                let camel = kebab_to_camel(kebab.as_str());
                if let Some(found) = find_lwc_file(root, &camel, "js").or_else(|| find_lwc_file(root, &camel, "html")) {
                    return Some(NavTarget {
                        rel_path: found,
                        line: 1,
                        label: format!("LWC <c-{}>", kebab.as_str()),
                    });
                }
            }
        }
        // 2. Template expression {prop} / onclick={handler} -> jump to JS/TS controller
        let clean_sym = symbol_at_cursor.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        if !clean_sym.is_empty() {
            for (_, p, exists) in list_lwc_companions(root, current_rel_path) {
                if exists && (p.ends_with(".js") || p.ends_with(".ts"))
                    && let Ok(js_src) = fs::read_to_string(root.join(&p)) {
                        for (idx, l) in js_src.lines().enumerate() {
                            if l.contains(clean_sym) {
                                return Some(NavTarget {
                                    rel_path: p,
                                    line: idx + 1,
                                    label: clean_sym.to_string(),
                                });
                            }
                        }
                    }
            }
        }
    }

    // 3. LWC JS/TS -> @salesforce/apex/ClassName.methodName
    if let Some(pos) = trimmed_line.find("@salesforce/apex/") {
        let rest = &trimmed_line[pos + "@salesforce/apex/".len()..];
        let spec = rest.split(['\'', '"', ';']).next().unwrap_or("");
        let mut parts = spec.split('.');
        if let (Some(cls), method_opt) = (parts.next(), parts.next())
            && let Some(target) = find_apex_class_definition(root, cls, method_opt) {
                return Some(target);
            }
    }

    // 4. General Apex Go to Definition across workspace
    let clean = symbol_at_cursor.trim();
    if !clean.is_empty() {
        if let Some(target) = find_apex_class_definition(root, clean, None) {
            return Some(target);
        }
        return find_apex_symbol_in_workspace(root, clean);
    }
    None
}

pub fn find_lwc_and_apex_references(root: &Path, symbol: &str) -> Vec<NavTarget> {
    let mut refs = Vec::new();
    let clean = symbol.trim();
    if clean.is_empty() {
        return refs;
    }
    let kebab_tag = format!("c-{}", camel_to_kebab(clean));
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let path_str = path.to_string_lossy();
        if path_str.contains("node_modules") || path_str.contains(".git") {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "cls" | "trigger" | "html" | "js" | "ts") {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        for (idx, line) in content.lines().enumerate() {
            if line.contains(clean) || line.contains(&kebab_tag) {
                refs.push(NavTarget {
                    rel_path: rel.clone(),
                    line: idx + 1,
                    label: line.trim().chars().take(90).collect(),
                });
                if refs.len() >= 150 {
                    return refs;
                }
            }
        }
    }
    refs
}

fn find_lwc_file(root: &Path, camel_name: &str, ext: &str) -> Option<String> {
    let target_name = format!("{camel_name}.{ext}");
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file()
            && entry.file_name().to_string_lossy().eq_ignore_ascii_case(&target_name) {
                let rel = entry.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
                if rel.to_ascii_lowercase().contains("/lwc/") {
                    return Some(rel);
                }
            }
    }
    None
}

fn find_apex_class_definition(root: &Path, class_name: &str, method_name: Option<&str>) -> Option<NavTarget> {
    let target_file = format!("{class_name}.cls");
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file()
            && entry.file_name().to_string_lossy().eq_ignore_ascii_case(&target_file)
        {
            let rel = entry.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            let mut line_num = 1usize;
            if let Some(m) = method_name
                && let Ok(src) = fs::read_to_string(entry.path()) {
                    for (idx, l) in src.lines().enumerate() {
                        if l.contains(&format!("{m}(")) {
                            line_num = idx + 1;
                            break;
                        }
                    }
                }
            return Some(NavTarget {
                rel_path: rel,
                line: line_num,
                label: method_name
                    .map(|m| format!("{class_name}.{m}"))
                    .unwrap_or_else(|| class_name.to_string()),
            });
        }
    }
    None
}

fn find_apex_symbol_in_workspace(root: &Path, symbol: &str) -> Option<NavTarget> {
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let ext = entry.path().extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "cls" && ext != "trigger" {
            continue;
        }
        let Ok(src) = fs::read_to_string(entry.path()) else {
            continue;
        };
        for (idx, l) in src.lines().enumerate() {
            let t = l.trim();
            if (t.contains(&format!("class {symbol}")) || t.contains(&format!("{symbol}(")))
                && !t.starts_with("//")
            {
                let rel = entry.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
                return Some(NavTarget {
                    rel_path: rel,
                    line: idx + 1,
                    label: symbol.to_string(),
                });
            }
        }
    }
    None
}

pub fn kebab_to_camel(kebab: &str) -> String {
    let mut out = String::new();
    let mut upper_next = false;
    for ch in kebab.chars() {
        if ch == '-' {
            upper_next = true;
        } else if upper_next {
            out.push(ch.to_ascii_uppercase());
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn camel_to_kebab(camel: &str) -> String {
    let mut out = String::new();
    for (idx, ch) in camel.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if idx > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_lwc_kebab_and_camel_case() {
        assert_eq!(kebab_to_camel("account-summary-card"), "accountSummaryCard");
        assert_eq!(camel_to_kebab("accountSummaryCard"), "account-summary-card");
    }
}
