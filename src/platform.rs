use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LanguageServerStatus {
    Stopped,
    Running,
    Error(String),
}

impl LanguageServerStatus {
    pub fn label(&self) -> &str {
        match self {
            Self::Stopped => "Stopped",
            Self::Running => "Running",
            Self::Error(_) => "Error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LanguageDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub extensions: Vec<&'static str>,
    pub grammar: &'static str,
    pub server_command: Option<&'static str>,
    pub server_args: Vec<&'static str>,
    pub formatter: Option<&'static str>,
    pub status: LanguageServerStatus,
}

#[derive(Clone, Debug)]
pub struct LanguageRegistry {
    pub languages: Vec<LanguageDefinition>,
}

impl Default for LanguageRegistry {
    fn default() -> Self {
        Self::default_wave_one()
    }
}

impl LanguageRegistry {
    /// Registers all Wave-1 languages from the Bille's IDE technical blueprint.
    pub fn default_wave_one() -> Self {
        let def = |id, name, group, extensions, grammar, server_command, server_args, formatter| LanguageDefinition {
            id,
            name,
            group,
            extensions,
            grammar,
            server_command,
            server_args,
            formatter,
            status: LanguageServerStatus::Stopped,
        };
        Self {
            languages: vec![
                // Salesforce
                def("apex", "Apex", "Salesforce", vec!["cls", "trigger", "apex"], "tree-sitter-apex", Some("apex-jorje-lsp"), vec!["--stdio"], Some("prettier-plugin-apex")),
                def("soql", "SOQL / SOSL", "Salesforce", vec!["soql", "sosl"], "tree-sitter-soql", None, vec![], None),
                // Web
                def("typescript", "TypeScript / LWC", "Web", vec!["ts", "tsx"], "tree-sitter-typescript", Some("typescript-language-server"), vec!["--stdio"], Some("prettier")),
                def("javascript", "JavaScript", "Web", vec!["js", "jsx", "mjs", "cjs"], "tree-sitter-javascript", Some("typescript-language-server"), vec!["--stdio"], Some("prettier")),
                def("html", "HTML / LWC Templates", "Web", vec!["html", "cmp"], "tree-sitter-html", Some("vscode-html-language-server"), vec!["--stdio"], Some("prettier")),
                def("css", "CSS", "Web", vec!["css"], "tree-sitter-css", Some("vscode-css-language-server"), vec!["--stdio"], Some("prettier")),
                def("json", "JSON", "Web", vec!["json"], "tree-sitter-json", Some("vscode-json-language-server"), vec!["--stdio"], Some("builtin-json")),
                // Systems
                def("rust", "Rust", "Systems", vec!["rs", "toml"], "tree-sitter-rust", Some("rust-analyzer"), vec![], Some("rustfmt")),
                def("cpp", "C / C++", "Systems", vec!["c", "h", "cpp", "hpp"], "tree-sitter-cpp", Some("clangd"), vec![], Some("clang-format")),
                def("go", "Go", "Systems", vec!["go"], "tree-sitter-go", Some("gopls"), vec![], Some("gofmt")),
                // Enterprise
                def("java", "Java", "Enterprise", vec!["java"], "tree-sitter-java", Some("jdtls"), vec![], Some("google-java-format")),
                def("csharp", "C#", "Enterprise", vec!["cs"], "tree-sitter-c-sharp", Some("roslyn-language-server"), vec!["--stdio"], Some("dotnet-format")),
                def("kotlin", "Kotlin", "Enterprise", vec!["kt", "kts"], "tree-sitter-kotlin", Some("kotlin-language-server"), vec![], Some("ktlint")),
                // Scripting
                def("python", "Python", "Scripting", vec!["py"], "tree-sitter-python", Some("pyright-langserver"), vec!["--stdio"], Some("ruff")),
                def("php", "PHP", "Scripting", vec!["php"], "tree-sitter-php", Some("intelephense"), vec!["--stdio"], None),
                def("ruby", "Ruby", "Scripting", vec!["rb"], "tree-sitter-ruby", Some("solargraph"), vec!["stdio"], Some("rubocop")),
                def("bash", "Bash / PowerShell", "Scripting", vec!["sh", "bash", "ps1", "zsh"], "tree-sitter-bash", Some("bash-language-server"), vec!["start"], None),
                // Data
                def("sql", "SQL", "Data", vec!["sql"], "tree-sitter-sql", Some("sqls"), vec![], None),
                def("yaml", "YAML", "Data", vec!["yml", "yaml"], "tree-sitter-yaml", Some("yaml-language-server"), vec!["--stdio"], Some("prettier")),
                def("xml", "XML / SF Metadata", "Data", vec!["xml", "svg"], "tree-sitter-xml", Some("lemminx"), vec![], Some("builtin-xml")),
                // Documentation
                def("markdown", "Markdown", "Documentation", vec!["md", "mdx", "markdown"], "tree-sitter-markdown", Some("marksman"), vec!["server"], Some("prettier")),
            ],
        }
    }

    pub fn find_for_path(&self, rel_path: &str) -> Option<&LanguageDefinition> {
        let lower = rel_path.to_lowercase();
        let ext = lower.rsplit('.').next()?;
        self.languages.iter().find(|l| l.extensions.contains(&ext))
    }

    #[allow(dead_code)]
    pub fn get_mut(&mut self, id: &str) -> Option<&mut LanguageDefinition> {
        self.languages.iter_mut().find(|l| l.id == id)
    }

    pub fn set_status(&mut self, id: &str, status: LanguageServerStatus) {
        if let Some(lang) = self.languages.iter_mut().find(|l| l.id == id) {
            lang.status = status;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtensionRuntime {
    BuiltIn,
    Wasm,
    ExternalProcess,
}

impl ExtensionRuntime {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built-In",
            Self::Wasm => "WASM",
            Self::ExternalProcess => "External",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionPermissions {
    pub workspace_read: bool,
    pub workspace_write: bool,
    pub network: bool,
    pub process_execution: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    pub description: String,
    pub runtime: ExtensionRuntime,
    pub enabled: bool,
    pub permissions: ExtensionPermissions,
    pub contributed_commands: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ExtensionRegistry {
    pub extensions: Vec<ExtensionManifest>,
}

impl Default for ExtensionRegistry {
    fn default() -> Self {
        Self::default_installed()
    }
}

impl ExtensionRegistry {
    pub fn default_installed() -> Self {
        Self {
            extensions: vec![
                ExtensionManifest {
                    id: "forge.salesforce".to_string(),
                    name: "Salesforce Developer Tools".to_string(),
                    version: "1.0.0".to_string(),
                    api_version: "1".to_string(),
                    description: "Apex, LWC, SOQL, Metadata Explorer, Org Manager, and 4-Step Deployment Workflow.".to_string(),
                    runtime: ExtensionRuntime::BuiltIn,
                    enabled: true,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: true,
                        network: true,
                        process_execution: true,
                    },
                    contributed_commands: vec![
                        "sf.deployWorkflow".to_string(),
                        "sf.validateDeploy".to_string(),
                        "sf.runApexTests".to_string(),
                        "sf.refreshOrgs".to_string(),
                    ],
                },
                ExtensionManifest {
                    id: "forge.git".to_string(),
                    name: "Git Source Control".to_string(),
                    version: "1.0.0".to_string(),
                    api_version: "1".to_string(),
                    description: "Staging, hunk-level diff staging, branches, remotes, stashes, blame, and commit history.".to_string(),
                    runtime: ExtensionRuntime::BuiltIn,
                    enabled: true,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: true,
                        network: true,
                        process_execution: true,
                    },
                    contributed_commands: vec!["git.refresh".to_string(), "git.stageHunk".to_string(), "git.blame".to_string()],
                },
                ExtensionManifest {
                    id: "forge.ai-agents".to_string(),
                    name: "Bille's AI Agent Platform".to_string(),
                    version: "1.0.0".to_string(),
                    api_version: "1".to_string(),
                    description: "Ask & Agent modes, Bille's Agent Harness integration, context engine, and approval-gated diffs.".to_string(),
                    runtime: ExtensionRuntime::BuiltIn,
                    enabled: true,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: true,
                        network: true,
                        process_execution: false,
                    },
                    contributed_commands: vec!["ai.startHarness".to_string(), "ai.askWorkspace".to_string()],
                },
                ExtensionManifest {
                    id: "forge.apex-lsp".to_string(),
                    name: "Apex Language Server Bridge".to_string(),
                    version: "0.9.0".to_string(),
                    api_version: "1".to_string(),
                    description: "External process LSP adapter providing Apex diagnostics and semantic navigation.".to_string(),
                    runtime: ExtensionRuntime::ExternalProcess,
                    enabled: true,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: false,
                        network: false,
                        process_execution: true,
                    },
                    contributed_commands: vec!["apex.lsp.restart".to_string()],
                },
                ExtensionManifest {
                    id: "forge.prettier-wasm".to_string(),
                    name: "Prettier Formatter (WASM)".to_string(),
                    version: "0.4.2".to_string(),
                    api_version: "1".to_string(),
                    description: "Sandboxed WebAssembly formatter component for JSON, XML, JS/TS, and Apex.".to_string(),
                    runtime: ExtensionRuntime::Wasm,
                    enabled: true,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: true,
                        network: false,
                        process_execution: false,
                    },
                    contributed_commands: vec!["editor.formatDocument".to_string()],
                },
                ExtensionManifest {
                    id: "forge.copado-bridge".to_string(),
                    name: "Copado Release Bridge (WASM)".to_string(),
                    version: "0.2.0".to_string(),
                    api_version: "1".to_string(),
                    description: "Optional sandboxed WASM integration for Copado-oriented deployment pipelines.".to_string(),
                    runtime: ExtensionRuntime::Wasm,
                    enabled: false,
                    permissions: ExtensionPermissions {
                        workspace_read: true,
                        workspace_write: false,
                        network: true,
                        process_execution: false,
                    },
                    contributed_commands: vec!["copado.inspectPipeline".to_string()],
                },
            ],
        }
    }

    #[allow(dead_code)]
    pub fn check_permission(&self, ext_id: &str, capability: &str) -> Result<(), String> {
        let Some(ext) = self.extensions.iter().find(|e| e.id == ext_id) else {
            return Err(format!("Extension `{ext_id}` is not installed."));
        };
        if !ext.enabled {
            return Err(format!("Extension `{}` is disabled.", ext.name));
        }
        let allowed = match capability {
            "workspace_read" => ext.permissions.workspace_read,
            "workspace_write" => ext.permissions.workspace_write,
            "network" => ext.permissions.network,
            "process_execution" => ext.permissions.process_execution,
            _ => false,
        };
        if allowed {
            Ok(())
        } else {
            Err(format!(
                "Permission denied: `{}` does not hold `{capability}` capability.",
                ext.id
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_registry_resolves_wave_one_languages() {
        let reg = LanguageRegistry::default_wave_one();
        assert!(reg.languages.len() >= 20);
        assert_eq!(reg.find_for_path("force-app/classes/ClaimService.cls").unwrap().id, "apex");
        assert_eq!(reg.find_for_path("src/main.rs").unwrap().id, "rust");
        assert_eq!(reg.find_for_path("lwc/card/card.ts").unwrap().id, "typescript");
        assert_eq!(reg.find_for_path("scripts/sync.py").unwrap().id, "python");
        assert_eq!(reg.find_for_path("cmd/main.go").unwrap().id, "go");
        assert_eq!(reg.find_for_path("queries/accounts.soql").unwrap().id, "soql");
        assert_eq!(reg.find_for_path("README.md").unwrap().id, "markdown");
        assert!(reg.find_for_path("notes.unknownext").is_none());
    }

    #[test]
    fn extension_registry_enforces_wasm_capabilities() {
        let mut reg = ExtensionRegistry::default_installed();
        assert!(reg.check_permission("forge.prettier-wasm", "workspace_read").is_ok());
        assert!(reg.check_permission("forge.prettier-wasm", "process_execution").is_err());
        assert!(reg.check_permission("forge.copado-bridge", "workspace_read").is_err());

        // Revoking workspace_read blocks file reads immediately
        let ext = reg.extensions.iter_mut().find(|e| e.id == "forge.prettier-wasm").unwrap();
        ext.permissions.workspace_read = false;
        assert!(reg.check_permission("forge.prettier-wasm", "workspace_read").is_err());
    }
}
