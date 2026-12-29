use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTemplateKind {
    SalesforceDx,
    Rust,
    TypeScript,
    JavaScript,
    Python,
    Go,
    Web,
    Blank,
}

impl ProjectTemplateKind {
    pub const ALL: &'static [Self] = &[
        Self::SalesforceDx,
        Self::Rust,
        Self::TypeScript,
        Self::JavaScript,
        Self::Python,
        Self::Go,
        Self::Web,
        Self::Blank,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SalesforceDx => "Salesforce DX (SFDX)",
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript (Node.js)",
            Self::JavaScript => "JavaScript (Node.js)",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Web => "Web (HTML / CSS / JS)",
            Self::Blank => "Blank Project",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::SalesforceDx => "SFDX",
            Self::Rust => "RS",
            Self::TypeScript => "TS",
            Self::JavaScript => "JS",
            Self::Python => "PY",
            Self::Go => "GO",
            Self::Web => "WEB",
            Self::Blank => "EMPTY",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SalesforceDx => "sfdx-project.json, force-app/main/default (Apex, LWC, Flows) & .forceignore",
            Self::Rust => "Cargo.toml + src/main.rs or src/lib.rs",
            Self::TypeScript => "package.json, tsconfig.json & src/index.ts",
            Self::JavaScript => "package.json & src/index.js",
            Self::Python => "pyproject.toml, main.py & tests/test_main.py",
            Self::Go => "go.mod & main.go",
            Self::Web => "index.html, styles.css & app.js",
            Self::Blank => "Clean folder with README.md",
        }
    }

    pub fn gitignore_preset(self) -> GitignorePreset {
        match self {
            Self::SalesforceDx => GitignorePreset::Salesforce,
            Self::Rust => GitignorePreset::Rust,
            Self::TypeScript | Self::JavaScript => GitignorePreset::Node,
            Self::Python => GitignorePreset::Python,
            Self::Go => GitignorePreset::Go,
            Self::Web | Self::Blank => GitignorePreset::General,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfdxTemplateVariant {
    Standard,
    Empty,
    Analytics,
}

impl SfdxTemplateVariant {
    pub const ALL: &'static [Self] = &[Self::Standard, Self::Empty, Self::Analytics];

    pub fn as_cli_arg(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Empty => "empty",
            Self::Analytics => "analytics",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard (force-app)",
            Self::Empty => "Empty",
            Self::Analytics => "Analytics",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RustTemplateVariant {
    Binary,
    Library,
}

impl RustTemplateVariant {
    pub fn label(self) -> &'static str {
        match self {
            Self::Binary => "Binary (src/main.rs)",
            Self::Library => "Library (src/lib.rs)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitignorePreset {
    Auto,
    Salesforce,
    Rust,
    Node,
    Python,
    Go,
    General,
    None,
}

impl GitignorePreset {
    pub const ALL: &'static [Self] = &[
        Self::Auto,
        Self::Salesforce,
        Self::Rust,
        Self::Node,
        Self::Python,
        Self::Go,
        Self::General,
        Self::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto-detect",
            Self::Salesforce => "Salesforce DX",
            Self::Rust => "Rust (Cargo)",
            Self::Node => "Node.js / TypeScript",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::General => "General",
            Self::None => "None",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewProjectOptions {
    pub name: String,
    pub parent_dir: PathBuf,
    pub kind: ProjectTemplateKind,
    pub sfdx_variant: SfdxTemplateVariant,
    pub sfdx_api_version: String,
    pub rust_variant: RustTemplateVariant,
    pub init_git: bool,
    pub create_gitignore: bool,
    pub initial_commit: bool,
}

#[derive(Clone, Debug)]
pub struct CreatedProject {
    pub project_dir: PathBuf,
    pub entry_file: Option<PathBuf>,
    pub summary_note: String,
}

pub fn validate_project_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty.".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Invalid project name.".to_string());
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err("Project name contains invalid path characters.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn detect_gitignore_preset(root: &Path) -> GitignorePreset {
    if root.join("sfdx-project.json").exists() {
        GitignorePreset::Salesforce
    } else if root.join("Cargo.toml").exists() {
        GitignorePreset::Rust
    } else if root.join("package.json").exists() {
        GitignorePreset::Node
    } else if root.join("pyproject.toml").exists() || root.join("requirements.txt").exists() {
        GitignorePreset::Python
    } else if root.join("go.mod").exists() {
        GitignorePreset::Go
    } else {
        GitignorePreset::General
    }
}

pub fn gitignore_for_preset(preset: GitignorePreset, root: &Path) -> &'static str {
    let resolved = match preset {
        GitignorePreset::Auto => detect_gitignore_preset(root),
        other => other,
    };
    match resolved {
        GitignorePreset::Salesforce => {
            ".sf/\n.sfdx/\n.localdevserver/\ndeploy/\nnode_modules/\n.env\n.DS_Store\nThumbs.db\n"
        }
        GitignorePreset::Rust => "/target/\n**/*.rs.bk\n.env\n.DS_Store\nThumbs.db\n",
        GitignorePreset::Node => {
            "node_modules/\ndist/\nbuild/\n.env\n.env.local\n*.log\n.DS_Store\nThumbs.db\n"
        }
        GitignorePreset::Python => {
            "__pycache__/\n*.py[cod]\n.venv/\nvenv/\ndist/\nbuild/\n*.egg-info/\n.pytest_cache/\n.env\n.DS_Store\n"
        }
        GitignorePreset::Go => "bin/\ndist/\n*.exe\n*.test\n.env\n.DS_Store\n",
        GitignorePreset::General | GitignorePreset::Auto => ".env\n.DS_Store\nThumbs.db\n*.log\n",
        GitignorePreset::None => "",
    }
}

pub fn write_gitignore_if_missing(root: &Path, preset: GitignorePreset) -> Result<bool, String> {
    let content = gitignore_for_preset(preset, root);
    if content.is_empty() {
        return Ok(false);
    }
    let path = root.join(".gitignore");
    if path.exists() {
        return Ok(false);
    }
    fs::write(&path, content).map_err(|e| format!("Failed to write .gitignore: {e}"))?;
    Ok(true)
}

pub fn init_git_repo(root: &Path, default_branch: &str, preset: GitignorePreset) -> Result<String, String> {
    let branch = if default_branch.trim().is_empty() {
        "main"
    } else {
        default_branch.trim()
    };

    let init_res = Command::new("git")
        .args(["init", "-b", branch])
        .current_dir(root)
        .output();

    match init_res {
        Ok(out) if out.status.success() => {}
        Ok(_) => {
            let fallback = Command::new("git")
                .args(["init"])
                .current_dir(root)
                .output()
                .map_err(|e| format!("Failed to run git init: {e}"))?;
            if !fallback.status.success() {
                let err = String::from_utf8_lossy(&fallback.stderr).trim().to_string();
                return Err(if err.is_empty() {
                    "git init failed".to_string()
                } else {
                    err
                });
            }
        }
        Err(e) => return Err(format!("Failed to start git: {e}")),
    }

    let gi_created = write_gitignore_if_missing(root, preset)?;
    Ok(if gi_created {
        format!("Initialized Git repository on branch '{branch}' with .gitignore.")
    } else {
        format!("Initialized Git repository on branch '{branch}'.")
    })
}

fn sanitize_crate_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("app_{out}")
    } else {
        out
    }
}

pub fn create_project(opts: &NewProjectOptions) -> Result<CreatedProject, String> {
    let name = validate_project_name(&opts.name)?;
    if !opts.parent_dir.exists() {
        fs::create_dir_all(&opts.parent_dir)
            .map_err(|e| format!("Failed to create parent directory: {e}"))?;
    }

    let project_dir = opts.parent_dir.join(&name);
    if project_dir.exists() {
        let has_entries = fs::read_dir(&project_dir)
            .map_err(|e| format!("Failed to read target directory: {e}"))?
            .next()
            .is_some();
        if has_entries {
            return Err(format!(
                "Directory '{}' already exists and is not empty.",
                project_dir.display()
            ));
        }
    } else {
        fs::create_dir_all(&project_dir)
            .map_err(|e| format!("Failed to create project directory: {e}"))?;
    }

    let mut notes = Vec::new();
    let entry_file: Option<PathBuf> = match opts.kind {
        ProjectTemplateKind::SalesforceDx => {
            create_sfdx_project(&opts.parent_dir, &project_dir, &name, opts, &mut notes)?
        }
        ProjectTemplateKind::Rust => {
            create_rust_project(&project_dir, &name, opts.rust_variant, &mut notes)?
        }
        ProjectTemplateKind::TypeScript => create_ts_project(&project_dir, &name)?,
        ProjectTemplateKind::JavaScript => create_js_project(&project_dir, &name)?,
        ProjectTemplateKind::Python => create_python_project(&project_dir, &name)?,
        ProjectTemplateKind::Go => create_go_project(&project_dir, &name)?,
        ProjectTemplateKind::Web => create_web_project(&project_dir, &name)?,
        ProjectTemplateKind::Blank => create_blank_project(&project_dir, &name)?,
    };

    if opts.create_gitignore {
        let _ = write_gitignore_if_missing(&project_dir, opts.kind.gitignore_preset())?;
    }

    if opts.init_git {
        let gi_preset = if opts.create_gitignore {
            opts.kind.gitignore_preset()
        } else {
            GitignorePreset::None
        };
        match init_git_repo(&project_dir, "main", gi_preset) {
            Ok(msg) => {
                notes.push(msg);
                if opts.initial_commit
                    && let Some(commit_note) = try_initial_commit(&project_dir) {
                        notes.push(commit_note);
                    }
            }
            Err(err) => notes.push(format!("Git init skipped: {err}")),
        }
    }

    Ok(CreatedProject {
        project_dir,
        entry_file,
        summary_note: if notes.is_empty() {
            format!("Created {} project '{name}'.", opts.kind.label())
        } else {
            notes.join(" ")
        },
    })
}

fn try_initial_commit(project_dir: &Path) -> Option<String> {
    let has_name = Command::new("git")
        .args(["config", "user.name"])
        .current_dir(project_dir)
        .output()
        .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty());
    let has_email = Command::new("git")
        .args(["config", "user.email"])
        .current_dir(project_dir)
        .output()
        .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty());
    if !has_name || !has_email {
        return Some("Initial commit skipped (configure git user.name & user.email in Git panel).".to_string());
    }

    let _ = Command::new("git")
        .args(["add", "-A"])
        .current_dir(project_dir)
        .output();
    match Command::new("git")
        .args(["commit", "-m", "Initial commit"])
        .current_dir(project_dir)
        .output()
    {
        Ok(out) if out.status.success() => Some("Created initial commit.".to_string()),
        _ => None,
    }
}

fn create_sfdx_project(
    parent_dir: &Path,
    project_dir: &Path,
    name: &str,
    opts: &NewProjectOptions,
    notes: &mut Vec<String>,
) -> Result<Option<PathBuf>, String> {
    // Try official `sf project generate` first when available
    let mut cmd = crate::harness_bridge::sf_command();
    let cli_ok = cmd
        .args([
            "project",
            "generate",
            "--name",
            name,
            "--template",
            opts.sfdx_variant.as_cli_arg(),
            "--output-dir",
            &parent_dir.to_string_lossy(),
        ])
        .output()
        .is_ok_and(|out| out.status.success());

    if cli_ok && project_dir.join("sfdx-project.json").exists() {
        notes.push("Generated via Salesforce CLI (`sf project generate`).".to_string());
        return Ok(Some(project_dir.join("sfdx-project.json")));
    }

    let api_ver = if opts.sfdx_api_version.trim().is_empty() {
        "62.0"
    } else {
        opts.sfdx_api_version.trim()
    };

    let sfdx_json = format!(
        "{{\n  \"packageDirectories\": [\n    {{\n      \"path\": \"force-app\",\n      \"default\": true\n    }}\n  ],\n  \"name\": \"{name}\",\n  \"namespace\": \"\",\n  \"sfdcLoginUrl\": \"https://login.salesforce.com\",\n  \"sourceApiVersion\": \"{api_ver}\"\n}}\n"
    );
    fs::write(project_dir.join("sfdx-project.json"), sfdx_json)
        .map_err(|e| format!("Failed to write sfdx-project.json: {e}"))?;

    let forceignore = "# List files or directories below to ignore them when running sf commands\npackage.xml\n**/jsconfig.json\n**/.eslintrc.json\n";
    fs::write(project_dir.join(".forceignore"), forceignore)
        .map_err(|e| format!("Failed to write .forceignore: {e}"))?;

    let readme = format!(
        "# {name}\n\nSalesforce DX project created in Bille's IDE (API v{api_ver}).\n"
    );
    fs::write(project_dir.join("README.md"), readme)
        .map_err(|e| format!("Failed to write README.md: {e}"))?;

    if opts.sfdx_variant != SfdxTemplateVariant::Empty {
        let classes_dir = project_dir.join("force-app/main/default/classes");
        let lwc_dir = project_dir.join("force-app/main/default/lwc");
        let flows_dir = project_dir.join("force-app/main/default/flows");
        fs::create_dir_all(&classes_dir)
            .map_err(|e| format!("Failed to create classes directory: {e}"))?;
        fs::create_dir_all(&lwc_dir)
            .map_err(|e| format!("Failed to create lwc directory: {e}"))?;
        fs::create_dir_all(&flows_dir)
            .map_err(|e| format!("Failed to create flows directory: {e}"))?;

        let sample_cls = "public with sharing class HelloWorld {\n    public static String greet(String name) {\n        return 'Hello, ' + name + '!';\n    }\n}\n";
        let sample_meta = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ApexClass xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>{api_ver}</apiVersion>\n    <status>Active</status>\n</ApexClass>\n"
        );
        fs::write(classes_dir.join("HelloWorld.cls"), sample_cls)
            .map_err(|e| format!("Failed to write HelloWorld.cls: {e}"))?;
        fs::write(classes_dir.join("HelloWorld.cls-meta.xml"), sample_meta)
            .map_err(|e| format!("Failed to write HelloWorld.cls-meta.xml: {e}"))?;
    }

    notes.push("Created Salesforce DX scaffold.".to_string());
    Ok(Some(project_dir.join("sfdx-project.json")))
}

fn create_rust_project(
    project_dir: &Path,
    name: &str,
    variant: RustTemplateVariant,
    notes: &mut Vec<String>,
) -> Result<Option<PathBuf>, String> {
    let crate_name = sanitize_crate_name(name);
    let kind_flag = match variant {
        RustTemplateVariant::Binary => "--bin",
        RustTemplateVariant::Library => "--lib",
    };

    let cargo_ok = Command::new("cargo")
        .args(["init", "--name", &crate_name, kind_flag])
        .current_dir(project_dir)
        .output()
        .is_ok_and(|o| o.status.success());

    if cargo_ok {
        notes.push("Initialized with `cargo init`.".to_string());
    } else {
        let cargo_toml = format!(
            "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"
        );
        fs::write(project_dir.join("Cargo.toml"), cargo_toml)
            .map_err(|e| format!("Failed to write Cargo.toml: {e}"))?;
        let src_dir = project_dir.join("src");
        fs::create_dir_all(&src_dir).map_err(|e| format!("Failed to create src/: {e}"))?;
        match variant {
            RustTemplateVariant::Binary => {
                fs::write(
                    src_dir.join("main.rs"),
                    "fn main() {\n    println!(\"Hello from Bille's IDE!\");\n}\n",
                )
                .map_err(|e| format!("Failed to write src/main.rs: {e}"))?;
            }
            RustTemplateVariant::Library => {
                fs::write(
                    src_dir.join("lib.rs"),
                    "pub fn add(left: u64, right: u64) -> u64 {\n    left + right\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn it_works() {\n        assert_eq!(add(2, 2), 4);\n    }\n}\n",
                )
                .map_err(|e| format!("Failed to write src/lib.rs: {e}"))?;
            }
        }
        notes.push("Created Rust Cargo scaffold.".to_string());
    }

    let entry = match variant {
        RustTemplateVariant::Binary => project_dir.join("src/main.rs"),
        RustTemplateVariant::Library => project_dir.join("src/lib.rs"),
    };
    Ok(Some(entry))
}

fn create_ts_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let pkg = format!(
        "{{\n  \"name\": \"{}\",\n  \"version\": \"0.1.0\",\n  \"private\": true,\n  \"scripts\": {{\n    \"build\": \"tsc\",\n    \"start\": \"node dist/index.js\"\n  }},\n  \"devDependencies\": {{\n    \"typescript\": \"^5.6.0\"\n  }}\n}}\n",
        sanitize_crate_name(name)
    );
    let tsconfig = "{\n  \"compilerOptions\": {\n    \"target\": \"ES2022\",\n    \"module\": \"NodeNext\",\n    \"moduleResolution\": \"NodeNext\",\n    \"rootDir\": \"src\",\n    \"outDir\": \"dist\",\n    \"strict\": true,\n    \"esModuleInterop\": true,\n    \"skipLibCheck\": true\n  },\n  \"include\": [\"src\"]\n}\n";
    let src_dir = project_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| format!("Failed to create src/: {e}"))?;
    let entry = src_dir.join("index.ts");

    fs::write(project_dir.join("package.json"), pkg)
        .map_err(|e| format!("Failed to write package.json: {e}"))?;
    fs::write(project_dir.join("tsconfig.json"), tsconfig)
        .map_err(|e| format!("Failed to write tsconfig.json: {e}"))?;
    fs::write(
        &entry,
        "export function greet(name: string): string {\n  return `Hello, ${name}!`;\n}\n\nconsole.log(greet(\"Bille's IDE\"));\n",
    )
    .map_err(|e| format!("Failed to write src/index.ts: {e}"))?;
    fs::write(project_dir.join("README.md"), format!("# {name}\n"))
        .map_err(|e| format!("Failed to write README.md: {e}"))?;
    Ok(Some(entry))
}

fn create_js_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let pkg = format!(
        "{{\n  \"name\": \"{}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"scripts\": {{\n    \"start\": \"node src/index.js\"\n  }}\n}}\n",
        sanitize_crate_name(name)
    );
    let src_dir = project_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| format!("Failed to create src/: {e}"))?;
    let entry = src_dir.join("index.js");

    fs::write(project_dir.join("package.json"), pkg)
        .map_err(|e| format!("Failed to write package.json: {e}"))?;
    fs::write(
        &entry,
        "export function greet(name) {\n  return `Hello, ${name}!`;\n}\n\nconsole.log(greet(\"Bille's IDE\"));\n",
    )
    .map_err(|e| format!("Failed to write src/index.js: {e}"))?;
    fs::write(project_dir.join("README.md"), format!("# {name}\n"))
        .map_err(|e| format!("Failed to write README.md: {e}"))?;
    Ok(Some(entry))
}

fn create_python_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let pkg_name = sanitize_crate_name(name).replace('-', "_");
    let pyproject = format!(
        "[project]\nname = \"{pkg_name}\"\nversion = \"0.1.0\"\ndescription = \"\"\nrequires-python = \">=3.11\"\ndependencies = []\n"
    );
    let entry = project_dir.join("main.py");
    let tests_dir = project_dir.join("tests");
    fs::create_dir_all(&tests_dir).map_err(|e| format!("Failed to create tests/: {e}"))?;

    fs::write(project_dir.join("pyproject.toml"), pyproject)
        .map_err(|e| format!("Failed to write pyproject.toml: {e}"))?;
    fs::write(
        &entry,
        "def greet(name: str) -> str:\n    return f\"Hello, {name}!\"\n\n\nif __name__ == \"__main__\":\n    print(greet(\"Bille's IDE\"))\n",
    )
    .map_err(|e| format!("Failed to write main.py: {e}"))?;
    fs::write(
        tests_dir.join("test_main.py"),
        "from main import greet\n\n\ndef test_greet() -> None:\n    assert greet(\"World\") == \"Hello, World!\"\n",
    )
    .map_err(|e| format!("Failed to write tests/test_main.py: {e}"))?;
    fs::write(project_dir.join("README.md"), format!("# {name}\n"))
        .map_err(|e| format!("Failed to write README.md: {e}"))?;
    Ok(Some(entry))
}

fn create_go_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let mod_name = sanitize_crate_name(name);
    let go_mod = format!("module {mod_name}\n\ngo 1.22\n");
    let entry = project_dir.join("main.go");

    fs::write(project_dir.join("go.mod"), go_mod)
        .map_err(|e| format!("Failed to write go.mod: {e}"))?;
    fs::write(
        &entry,
        "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Println(\"Hello from Bille's IDE!\")\n}\n",
    )
    .map_err(|e| format!("Failed to write main.go: {e}"))?;
    fs::write(project_dir.join("README.md"), format!("# {name}\n"))
        .map_err(|e| format!("Failed to write README.md: {e}"))?;
    Ok(Some(entry))
}

fn create_web_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let entry = project_dir.join("index.html");
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"UTF-8\" />\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n  <title>{name}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\" />\n</head>\n<body>\n  <main class=\"card\">\n    <h1>{name}</h1>\n    <p id=\"status\">Ready in Bille's IDE.</p>\n  </main>\n  <script src=\"app.js\"></script>\n</body>\n</html>\n"
    );
    let css = ":root {\n  font-family: system-ui, -apple-system, sans-serif;\n  background: #0d1117;\n  color: #e6edf3;\n}\n\nbody {\n  margin: 0;\n  min-height: 100vh;\n  display: grid;\n  place-items: center;\n}\n\n.card {\n  padding: 2rem;\n  border: 1px solid #30363d;\n  border-radius: 12px;\n  background: #161b22;\n}\n";
    let js = "console.log(\"Web project initialized\");\n";

    fs::write(&entry, html).map_err(|e| format!("Failed to write index.html: {e}"))?;
    fs::write(project_dir.join("styles.css"), css)
        .map_err(|e| format!("Failed to write styles.css: {e}"))?;
    fs::write(project_dir.join("app.js"), js)
        .map_err(|e| format!("Failed to write app.js: {e}"))?;
    Ok(Some(entry))
}

fn create_blank_project(project_dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let readme = project_dir.join("README.md");
    fs::write(&readme, format!("# {name}\n"))
        .map_err(|e| format!("Failed to write README.md: {e}"))?;
    Ok(Some(readme))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "billes_ide_proj_test_{label}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_project_names() {
        assert!(validate_project_name("my-app").is_ok());
        assert!(validate_project_name("   ").is_err());
        assert!(validate_project_name("bad/name").is_err());
        assert!(validate_project_name("..").is_err());
    }

    #[test]
    fn creates_typescript_and_python_projects_with_gitignore() {
        let root = temp_dir("ts_py");
        let ts = create_project(&NewProjectOptions {
            name: "demo-ts".to_string(),
            parent_dir: root.clone(),
            kind: ProjectTemplateKind::TypeScript,
            sfdx_variant: SfdxTemplateVariant::Standard,
            sfdx_api_version: "62.0".to_string(),
            rust_variant: RustTemplateVariant::Binary,
            init_git: false,
            create_gitignore: true,
            initial_commit: false,
        })
        .expect("ts project");
        assert!(ts.project_dir.join("package.json").exists());
        assert!(ts.project_dir.join("tsconfig.json").exists());
        assert!(ts.project_dir.join("src/index.ts").exists());
        assert!(ts.project_dir.join(".gitignore").exists());

        let py = create_project(&NewProjectOptions {
            name: "demo-py".to_string(),
            parent_dir: root.clone(),
            kind: ProjectTemplateKind::Python,
            sfdx_variant: SfdxTemplateVariant::Standard,
            sfdx_api_version: "62.0".to_string(),
            rust_variant: RustTemplateVariant::Binary,
            init_git: true,
            create_gitignore: true,
            initial_commit: false,
        })
        .expect("py project");
        assert!(py.project_dir.join("pyproject.toml").exists());
        assert!(py.project_dir.join("main.py").exists());
        assert!(py.project_dir.join(".git").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn creates_sfdx_project_scaffold() {
        let root = temp_dir("sfdx");
        let sf = create_project(&NewProjectOptions {
            name: "demo-sf".to_string(),
            parent_dir: root.clone(),
            kind: ProjectTemplateKind::SalesforceDx,
            sfdx_variant: SfdxTemplateVariant::Standard,
            sfdx_api_version: "62.0".to_string(),
            rust_variant: RustTemplateVariant::Binary,
            init_git: false,
            create_gitignore: true,
            initial_commit: false,
        })
        .expect("sfdx project");
        assert!(sf.project_dir.join("sfdx-project.json").exists());
        assert!(sf.project_dir.join(".forceignore").exists());
        assert!(sf.project_dir.join(".gitignore").exists());
        assert_eq!(detect_gitignore_preset(&sf.project_dir), GitignorePreset::Salesforce);

        let _ = fs::remove_dir_all(&root);
    }
}
