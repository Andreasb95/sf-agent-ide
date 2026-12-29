use crate::theme::IdeThemePreset;
use eframe::egui::{self, Color32, FontFamily, TextFormat, text::LayoutJob};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightLang {
    Apex,
    Rust,
    JsTs,
    Python,
    Go,
    JavaCSharp,
    Sql,
    Yaml,
    Shell,
    XmlHtml,
    Json,
    Markdown,
    Plain,
}

impl HighlightLang {
    pub fn from_path(rel_path: &str) -> Self {
        let lower = rel_path.to_lowercase();
        if lower.ends_with(".cls") || lower.ends_with(".trigger") || lower.ends_with(".apex") {
            Self::Apex
        } else if lower.ends_with(".soql") || lower.ends_with(".sql") {
            Self::Sql
        } else if lower.ends_with(".rs") || lower.ends_with(".toml") {
            Self::Rust
        } else if lower.ends_with(".js")
            || lower.ends_with(".mjs")
            || lower.ends_with(".cjs")
            || lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".jsx")
            || lower.ends_with(".css")
        {
            Self::JsTs
        } else if lower.ends_with(".py") {
            Self::Python
        } else if lower.ends_with(".go") {
            Self::Go
        } else if lower.ends_with(".java")
            || lower.ends_with(".cs")
            || lower.ends_with(".kt")
            || lower.ends_with(".c")
            || lower.ends_with(".cpp")
            || lower.ends_with(".h")
            || lower.ends_with(".hpp")
        {
            Self::JavaCSharp
        } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
            Self::Yaml
        } else if lower.ends_with(".sh")
            || lower.ends_with(".bash")
            || lower.ends_with(".ps1")
            || lower.ends_with(".zsh")
        {
            Self::Shell
        } else if lower.ends_with(".xml") || lower.ends_with(".html") || lower.ends_with(".svg") || lower.ends_with(".cmp") {
            Self::XmlHtml
        } else if lower.ends_with(".json") {
            Self::Json
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            Self::Markdown
        } else {
            Self::Plain
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Apex => "Apex",
            Self::Rust => "Rust",
            Self::JsTs => "JS / TS / LWC",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::JavaCSharp => "Java / C# / C++",
            Self::Sql => "SQL / SOQL",
            Self::Yaml => "YAML",
            Self::Shell => "Shell",
            Self::XmlHtml => "XML / HTML",
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::Plain => "Plain Text",
        }
    }
}

#[derive(Clone, Copy)]
pub struct SyntaxPalette {
    pub plain: Color32,
    pub keyword: Color32,
    pub type_name: Color32,
    pub annotation: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub number: Color32,
    pub tag_or_key: Color32,
    pub function_name: Color32,
}

impl SyntaxPalette {
    pub fn for_preset(preset: IdeThemePreset) -> Self {
        match preset {
            // VS Code Dark+ / Dark Modern inspired syntax palette
            IdeThemePreset::ForgeDark => Self {
                plain: Color32::from_rgb(0x9C, 0xDC, 0xFE),
                keyword: Color32::from_rgb(0x56, 0x9C, 0xD6),
                type_name: Color32::from_rgb(0x4E, 0xC9, 0xB0),
                annotation: Color32::from_rgb(0xDC, 0xDC, 0xAA),
                string: Color32::from_rgb(0xCE, 0x91, 0x78),
                comment: Color32::from_rgb(0x6A, 0x99, 0x55),
                number: Color32::from_rgb(0xB5, 0xCE, 0xA8),
                tag_or_key: Color32::from_rgb(0x56, 0x9C, 0xD6),
                function_name: Color32::from_rgb(0xDC, 0xDC, 0xAA),
            },
            IdeThemePreset::ForgeLight => Self {
                plain: Color32::from_rgb(0x0F, 0x17, 0x2A),
                keyword: Color32::from_rgb(0x6D, 0x4A, 0xFF),
                type_name: Color32::from_rgb(0x0E, 0x74, 0x90),
                annotation: Color32::from_rgb(0x1D, 0x6F, 0xE2),
                string: Color32::from_rgb(0x15, 0x80, 0x3D),
                comment: Color32::from_rgb(0x64, 0x74, 0x8B),
                number: Color32::from_rgb(0xB4, 0x53, 0x09),
                tag_or_key: Color32::from_rgb(0x1D, 0x4E, 0xD8),
                function_name: Color32::from_rgb(0x03, 0x69, 0xA1),
            },
            // Harmonized with Stitch DESIGN.md (Cobalt Forge + Teal Signal + Coral)
            IdeThemePreset::CobaltForge => Self {
                plain: Color32::from_rgb(0xE3, 0xE2, 0xE6),
                keyword: Color32::from_rgb(0xB4, 0xC5, 0xFF),
                type_name: Color32::from_rgb(0x4F, 0xDB, 0xC8),
                annotation: Color32::from_rgb(0x60, 0xA5, 0xFA),
                string: Color32::from_rgb(0xFF, 0xB5, 0x96),
                comment: Color32::from_rgb(0x8D, 0x90, 0xA0),
                number: Color32::from_rgb(0x34, 0xD3, 0x99),
                tag_or_key: Color32::from_rgb(0xB4, 0xC5, 0xFF),
                function_name: Color32::from_rgb(0xE3, 0xE2, 0xE6),
            },
            IdeThemePreset::TokyoNight => Self {
                plain: Color32::from_rgb(0xC0, 0xCA, 0xF5),
                keyword: Color32::from_rgb(0xBB, 0x9A, 0xF7),
                type_name: Color32::from_rgb(0x2A, 0xC3, 0xDE),
                annotation: Color32::from_rgb(0xFF, 0x9E, 0x64),
                string: Color32::from_rgb(0x9E, 0xCE, 0x6A),
                comment: Color32::from_rgb(0x56, 0x5F, 0x89),
                number: Color32::from_rgb(0xFF, 0x9E, 0x64),
                tag_or_key: Color32::from_rgb(0x7A, 0xA2, 0xF7),
                function_name: Color32::from_rgb(0x7D, 0xCF, 0xFF),
            },
            IdeThemePreset::CatppuccinMocha => Self {
                plain: Color32::from_rgb(0xCD, 0xD6, 0xF4),
                keyword: Color32::from_rgb(0xCB, 0xA6, 0xF7),
                type_name: Color32::from_rgb(0xF9, 0xE2, 0xAF),
                annotation: Color32::from_rgb(0xFA, 0xB3, 0x87),
                string: Color32::from_rgb(0xA6, 0xE3, 0xA1),
                comment: Color32::from_rgb(0x6C, 0x70, 0x86),
                number: Color32::from_rgb(0xFA, 0xB3, 0x87),
                tag_or_key: Color32::from_rgb(0x89, 0xB4, 0xFA),
                function_name: Color32::from_rgb(0x74, 0xC7, 0xEC),
            },
            IdeThemePreset::NordicAurora => Self {
                plain: Color32::from_rgb(0xEC, 0xEF, 0xF4),
                keyword: Color32::from_rgb(0x81, 0xA1, 0xC1),
                type_name: Color32::from_rgb(0x8F, 0xBC, 0xBB),
                annotation: Color32::from_rgb(0xB4, 0x8E, 0xAD),
                string: Color32::from_rgb(0xA3, 0xBE, 0x8C),
                comment: Color32::from_rgb(0x61, 0x6E, 0x88),
                number: Color32::from_rgb(0xB4, 0x8E, 0xAD),
                tag_or_key: Color32::from_rgb(0x88, 0xC0, 0xD0),
                function_name: Color32::from_rgb(0xEB, 0xCB, 0x8B),
            },
            IdeThemePreset::SolarLight => Self {
                plain: Color32::from_rgb(0x1E, 0x29, 0x3B),
                keyword: Color32::from_rgb(0xBE, 0x12, 0x3C),
                type_name: Color32::from_rgb(0x03, 0x69, 0xA1),
                annotation: Color32::from_rgb(0x7C, 0x3A, 0xED),
                string: Color32::from_rgb(0x15, 0x80, 0x3D),
                comment: Color32::from_rgb(0x64, 0x74, 0x8B),
                number: Color32::from_rgb(0xB4, 0x53, 0x09),
                tag_or_key: Color32::from_rgb(0x1D, 0x4E, 0xD8),
                function_name: Color32::from_rgb(0x43, 0x38, 0xCA),
            },
        }
    }
}

const APEX_KEYWORDS: &[&str] = &[
    "public", "private", "global", "protected", "class", "interface", "enum", "extends",
    "implements", "with", "without", "inherited", "sharing", "static", "final", "void",
    "return", "if", "else", "for", "while", "do", "try", "catch", "finally", "throw", "new",
    "true", "false", "null", "trigger", "on", "before", "after", "insert", "update", "delete",
    "undelete", "virtual", "abstract", "override", "testmethod", "SELECT", "FROM", "WHERE",
    "LIMIT", "ORDER", "BY", "GROUP", "AND", "OR", "IN", "WITH", "SECURITY_ENFORCED",
    "USER_MODE", "this", "super", "instanceof", "switch", "when",
];

const APEX_TYPES: &[&str] = &[
    "String", "Integer", "Long", "Double", "Decimal", "Boolean", "Date", "Datetime", "Id",
    "List", "Set", "Map", "SObject", "Account", "Contact", "Lead", "Opportunity", "Case",
    "Database", "System", "Test", "Schema", "Assert", "Exception", "DmlException",
];

const RUST_KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "mod", "use", "match",
    "if", "else", "for", "while", "loop", "return", "break", "continue", "in", "as", "ref",
    "const", "static", "type", "where", "async", "await", "move", "true", "false", "self",
    "Self", "crate", "super", "unsafe", "extern", "dyn", "Some", "None", "Ok", "Err",
];

const RUST_TYPES: &[&str] = &[
    "String", "str", "usize", "isize", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64",
    "f32", "f64", "bool", "char", "Vec", "Option", "Result", "HashMap", "HashSet", "BTreeMap",
    "Path", "PathBuf", "Arc", "Mutex", "Box", "Color32",
];

const JS_KEYWORDS: &[&str] = &[
    "import", "export", "default", "from", "const", "let", "var", "function", "async",
    "await", "return", "if", "else", "for", "while", "switch", "case", "try", "catch",
    "finally", "throw", "new", "class", "extends", "implements", "interface", "type",
    "true", "false", "null", "undefined", "this", "typeof", "instanceof", "of", "in",
];

const JS_TYPES: &[&str] = &[
    "LightningElement", "Promise", "Array", "Object", "Map", "Set", "Date", "RegExp",
    "Error", "console", "window", "document", "string", "number", "boolean", "void",
];

const PYTHON_KEYWORDS: &[&str] = &[
    "def", "class", "import", "from", "as", "return", "if", "elif", "else", "for", "while",
    "try", "except", "finally", "with", "yield", "lambda", "pass", "break", "continue",
    "and", "or", "not", "in", "is", "True", "False", "None", "async", "await", "raise",
];

const GO_KEYWORDS: &[&str] = &[
    "package", "import", "func", "type", "struct", "interface", "var", "const", "return",
    "if", "else", "for", "range", "switch", "case", "default", "go", "defer", "chan",
    "select", "map", "make", "nil", "true", "false",
];

const JAVA_CS_KEYWORDS: &[&str] = &[
    "public", "private", "protected", "class", "interface", "enum", "struct", "namespace",
    "using", "import", "package", "static", "final", "const", "void", "return", "if", "else",
    "for", "while", "switch", "case", "try", "catch", "finally", "throw", "new", "this",
    "super", "extends", "implements", "override", "virtual", "async", "await", "true", "false",
    "null", "auto", "include", "template", "typename",
];

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "JOIN", "INNER", "LEFT", "RIGHT", "ON", "GROUP", "ORDER",
    "BY", "LIMIT", "OFFSET", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "AND",
    "OR", "NOT", "IN", "IS", "NULL", "AS", "WITH", "SECURITY_ENFORCED", "USER_MODE", "LIKE",
    "select", "from", "where", "limit", "order", "by", "group", "and", "or", "in", "as",
];

const SHELL_KEYWORDS: &[&str] = &[
    "if", "then", "else", "fi", "for", "in", "do", "done", "while", "case", "esac", "export",
    "local", "function", "return", "param", "foreach", "true", "false",
];

fn is_keyword(lang: HighlightLang, word: &str) -> bool {
    match lang {
        HighlightLang::Apex => APEX_KEYWORDS.contains(&word),
        HighlightLang::Rust => RUST_KEYWORDS.contains(&word),
        HighlightLang::JsTs => JS_KEYWORDS.contains(&word),
        HighlightLang::Python => PYTHON_KEYWORDS.contains(&word),
        HighlightLang::Go => GO_KEYWORDS.contains(&word),
        HighlightLang::JavaCSharp => JAVA_CS_KEYWORDS.contains(&word),
        HighlightLang::Sql => SQL_KEYWORDS.contains(&word),
        HighlightLang::Yaml => matches!(word, "true" | "false" | "null" | "yes" | "no"),
        HighlightLang::Shell => SHELL_KEYWORDS.contains(&word),
        HighlightLang::Json => matches!(word, "true" | "false" | "null"),
        _ => false,
    }
}

fn is_builtin_type(lang: HighlightLang, word: &str) -> bool {
    let list_hit = match lang {
        HighlightLang::Apex => APEX_TYPES.contains(&word),
        HighlightLang::Rust => RUST_TYPES.contains(&word),
        HighlightLang::JsTs => JS_TYPES.contains(&word),
        HighlightLang::Python => matches!(word, "str" | "int" | "float" | "bool" | "list" | "dict" | "set" | "tuple" | "Any" | "Optional"),
        HighlightLang::Go => matches!(word, "string" | "int" | "int64" | "float64" | "bool" | "byte" | "error" | "any"),
        HighlightLang::JavaCSharp => matches!(word, "String" | "List" | "Map" | "Set" | "Integer" | "Boolean" | "Task" | "Dictionary" | "int" | "bool" | "double"),
        _ => false,
    };
    if list_hit {
        return true;
    }
    matches!(
        lang,
        HighlightLang::Apex | HighlightLang::Rust | HighlightLang::JsTs | HighlightLang::Python | HighlightLang::Go | HighlightLang::JavaCSharp
    ) && word.len() >= 2
        && word.as_bytes()[0].is_ascii_uppercase()
        && word.chars().any(|c| c.is_ascii_lowercase())
}

#[allow(dead_code)]
pub fn highlight_code(code: &str, dark_mode: bool, font_size: f32) -> LayoutJob {
    let preset = if dark_mode {
        IdeThemePreset::CobaltForge
    } else {
        IdeThemePreset::SolarLight
    };
    highlight_code_for_file(code, "file.cls", preset, font_size)
}

pub fn highlight_code_for_file(
    code: &str,
    rel_path: &str,
    preset: IdeThemePreset,
    font_size: f32,
) -> LayoutJob {
    let lang = HighlightLang::from_path(rel_path);
    let palette = SyntaxPalette::for_preset(preset);
    let mut job = LayoutJob {
        text: String::with_capacity(code.len()),
        sections: Vec::with_capacity((code.len() / 8).clamp(16, 4096)),
        ..Default::default()
    };
    let font_id = egui::FontId::new(font_size, FontFamily::Monospace);

    let line_h = (font_size * 1.55).round();
    let push = |job: &mut LayoutJob, text: &str, color: Color32| {
        if !text.is_empty() {
            let start = job.text.len();
            job.text.push_str(text);
            let end = job.text.len();
            if let Some(last) = job.sections.last_mut()
                && last.byte_range.end == start
                && last.format.color == color
            {
                last.byte_range.end = end;
            } else {
                job.sections.push(egui::text::LayoutSection {
                    leading_space: 0.0,
                    byte_range: start..end,
                    format: TextFormat {
                        font_id: font_id.clone(),
                        color,
                        line_height: Some(line_h),
                        ..Default::default()
                    },
                });
            }
        }
    };

    if lang == HighlightLang::Markdown {
        for segment in code.split_inclusive('\n') {
            let trimmed = segment.trim_start();
            if trimmed.starts_with('#') {
                push(&mut job, segment, palette.keyword);
            } else if trimmed.starts_with("```") {
                push(&mut job, segment, palette.comment);
            } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                let mut i = 0;
                while i < segment.len() {
                    if let Some(bt) = segment[i..].find('`') {
                        push(&mut job, &segment[i..i + bt], palette.plain);
                        let start = i + bt;
                        let end = segment[start + 1..]
                            .find('`')
                            .map(|p| start + 1 + p + 1)
                            .unwrap_or(segment.len());
                        push(&mut job, &segment[start..end], palette.string);
                        i = end;
                    } else {
                        push(&mut job, &segment[i..], palette.plain);
                        break;
                    }
                }
            } else {
                let mut i = 0;
                while i < segment.len() {
                    if let Some(bt) = segment[i..].find('`') {
                        push(&mut job, &segment[i..i + bt], palette.plain);
                        let start = i + bt;
                        let end = segment[start + 1..]
                            .find('`')
                            .map(|p| start + 1 + p + 1)
                            .unwrap_or(segment.len());
                        push(&mut job, &segment[start..end], palette.string);
                        i = end;
                    } else {
                        push(&mut job, &segment[i..], palette.plain);
                        break;
                    }
                }
            }
        }
        return job;
    }

    let bytes = code.as_bytes();
    let mut i = 0;
    let mut inside_xml_tag = false;
    let mut bracket_depth: usize = 0;
    let rainbow_brackets: [Color32; 3] = if preset.is_dark() {
        [
            Color32::from_rgb(0xFF, 0xD7, 0x00), // Gold
            Color32::from_rgb(0xDA, 0x70, 0xD6), // Violet
            Color32::from_rgb(0x17, 0x9F, 0xFF), // Sky Blue
        ]
    } else {
        [
            Color32::from_rgb(0x04, 0x31, 0xFA),
            Color32::from_rgb(0xAF, 0x00, 0xDB),
            Color32::from_rgb(0x31, 0x93, 0x31),
        ]
    };

    while i < bytes.len() {
        let rest = &code[i..];

        // XML / HTML comment
        if lang == HighlightLang::XmlHtml && rest.starts_with("<!--") {
            let end = rest.find("-->").map(|p| i + p + 3).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // Hash line comment (Python, YAML, Shell)
        if matches!(lang, HighlightLang::Python | HighlightLang::Yaml | HighlightLang::Shell) && bytes[i] == b'#' {
            let end = rest.find('\n').map(|p| i + p).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // SQL line comment (--)
        if lang == HighlightLang::Sql && rest.starts_with("--") {
            let end = rest.find('\n').map(|p| i + p).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // Line comment
        if !matches!(lang, HighlightLang::XmlHtml | HighlightLang::Json | HighlightLang::Python | HighlightLang::Yaml) && rest.starts_with("//") {
            let end = rest.find('\n').map(|p| i + p).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // Block comment
        if !matches!(lang, HighlightLang::XmlHtml | HighlightLang::Json | HighlightLang::Python | HighlightLang::Yaml) && rest.starts_with("/*") {
            let end = rest.find("*/").map(|p| i + p + 2).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // XML / HTML tag open/close
        if lang == HighlightLang::XmlHtml && bytes[i] == b'<' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j] == b'/' || bytes[j] == b'?' || bytes[j] == b'!') {
                j += 1;
            }
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b':' | b'-' | b'_' | b'.'))
            {
                j += 1;
            }
            push(&mut job, &code[i..j], palette.tag_or_key);
            inside_xml_tag = true;
            i = j;
            continue;
        }

        if lang == HighlightLang::XmlHtml && (rest.starts_with("/>") || rest.starts_with("?>")) {
            push(&mut job, &code[i..i + 2], palette.tag_or_key);
            inside_xml_tag = false;
            i += 2;
            continue;
        }
        if lang == HighlightLang::XmlHtml && bytes[i] == b'>' {
            push(&mut job, ">", palette.tag_or_key);
            inside_xml_tag = false;
            i += 1;
            continue;
        }

        // Rust attribute #[...] or #![...]
        if lang == HighlightLang::Rust && (rest.starts_with("#[") || rest.starts_with("#![")) {
            let end = rest.find(']').map(|p| i + p + 1).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.annotation);
            i = end;
            continue;
        }

        // Strings ('...', "...", `...`)
        if bytes[i] == b'\'' || bytes[i] == b'"' || (lang == HighlightLang::JsTs && bytes[i] == b'`') {
            let quote = bytes[i];
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote || (quote != b'`' && bytes[j] == b'\n') {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let color = if lang == HighlightLang::Json && quote == b'"' {
                let tail = code[j..].trim_start();
                if tail.starts_with(':') {
                    palette.tag_or_key
                } else {
                    palette.string
                }
            } else {
                palette.string
            };
            push(&mut job, &code[i..j], color);
            i = j;
            continue;
        }

        // Annotations / decorators (@AuraEnabled, @isTest, @api)
        if bytes[i] == b'@' && matches!(lang, HighlightLang::Apex | HighlightLang::JsTs) {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            push(&mut job, &code[i..j], palette.annotation);
            i = j;
            continue;
        }

        // XML attribute names inside tags
        if lang == HighlightLang::XmlHtml && inside_xml_tag && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            let mut j = i + 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'-' | b'_' | b':'))
            {
                j += 1;
            }
            let tail = code[j..].trim_start();
            let col = if tail.starts_with('=') {
                palette.annotation
            } else {
                palette.plain
            };
            push(&mut job, &code[i..j], col);
            i = j;
            continue;
        }

        // Identifiers / Keywords / Types / Macros / Functions
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let word = &code[i..j];
            let next_byte = bytes.get(j).copied();
            let color = if lang == HighlightLang::Yaml && code[j..].trim_start().starts_with(':') {
                palette.tag_or_key
            } else if is_keyword(lang, word) {
                palette.keyword
            } else if lang == HighlightLang::Rust && next_byte == Some(b'!') {
                j += 1;
                palette.annotation
            } else if is_builtin_type(lang, word) {
                palette.type_name
            } else if next_byte == Some(b'(') && !matches!(lang, HighlightLang::XmlHtml | HighlightLang::Json | HighlightLang::Yaml) {
                palette.function_name
            } else {
                palette.plain
            };
            push(&mut job, &code[i..j], color);
            i = j;
            continue;
        }

        // Numbers
        if bytes[i].is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_') {
                j += 1;
            }
            push(&mut job, &code[i..j], palette.number);
            i = j;
            continue;
        }

        // Rainbow Bracket Pair Colorization for (), [], {}
        if !matches!(lang, HighlightLang::XmlHtml | HighlightLang::Markdown | HighlightLang::Plain) {
            let b = bytes[i];
            if matches!(b, b'(' | b'[' | b'{') {
                let col = rainbow_brackets[bracket_depth % rainbow_brackets.len()];
                bracket_depth += 1;
                push(&mut job, &code[i..i + 1], col);
                i += 1;
                continue;
            }
            if matches!(b, b')' | b']' | b'}') {
                bracket_depth = bracket_depth.saturating_sub(1);
                let col = rainbow_brackets[bracket_depth % rainbow_brackets.len()];
                push(&mut job, &code[i..i + 1], col);
                i += 1;
                continue;
            }
        }

        let ch_len = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        push(&mut job, &code[i..i + ch_len], palette.plain);
        i += ch_len;
    }

    job
}

#[derive(Clone, Debug)]
pub struct HighlightOverlay {
    pub byte_range: std::ops::Range<usize>,
    pub background: Option<Color32>,
    pub underline: Option<egui::Stroke>,
}

/// Splits `LayoutJob` sections at exact UTF-8 byte boundaries to apply background/underline overlays
/// (search matches, word occurrences, matching brackets, diagnostic underlines) without losing syntax colors.
pub fn apply_layout_overlays(job: &mut LayoutJob, overlays: &[HighlightOverlay]) {
    if overlays.is_empty() || job.sections.is_empty() {
        return;
    }
    let text_len = job.text.len();
    let mut valid_overlays: Vec<&HighlightOverlay> = overlays
        .iter()
        .filter(|o| {
            o.byte_range.start < o.byte_range.end
                && o.byte_range.end <= text_len
                && job.text.is_char_boundary(o.byte_range.start)
                && job.text.is_char_boundary(o.byte_range.end)
        })
        .collect();
    if valid_overlays.is_empty() {
        return;
    }
    valid_overlays.sort_unstable_by_key(|o| (o.byte_range.start, o.byte_range.end));

    let old_sections = std::mem::take(&mut job.sections);
    let mut new_sections = Vec::with_capacity(old_sections.len() + valid_overlays.len() * 2);
    let mut cuts: Vec<usize> = Vec::with_capacity(8);
    let mut active_start = 0usize;
    let mut prev_s_start = 0usize;

    for sec in old_sections {
        let s_start = sec.byte_range.start;
        let s_end = sec.byte_range.end;
        if s_start < prev_s_start {
            active_start = 0;
        }
        prev_s_start = s_start;
        while active_start < valid_overlays.len() && valid_overlays[active_start].byte_range.end <= s_start {
            active_start += 1;
        }

        cuts.clear();
        for ov in &valid_overlays[active_start..] {
            if ov.byte_range.start >= s_end {
                break;
            }
            if ov.byte_range.end > s_start {
                if cuts.is_empty() {
                    cuts.push(s_start);
                    cuts.push(s_end);
                }
                let a = ov.byte_range.start.max(s_start);
                let b = ov.byte_range.end.min(s_end);
                cuts.push(a);
                cuts.push(b);
            }
        }
        if cuts.is_empty() {
            new_sections.push(sec);
            continue;
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a >= b {
                continue;
            }
            let mut fmt = sec.format.clone();
            for ov in &valid_overlays[active_start..] {
                if ov.byte_range.start >= b {
                    break;
                }
                if ov.byte_range.start <= a && ov.byte_range.end >= b {
                    if let Some(bg) = ov.background {
                        fmt.background = bg;
                    }
                    if let Some(ul) = ov.underline {
                        fmt.underline = ul;
                    }
                }
            }
            new_sections.push(egui::text::LayoutSection {
                leading_space: if a == s_start { sec.leading_space } else { 0.0 },
                byte_range: a..b,
                format: fmt,
            });
        }
    }

    job.sections = new_sections;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_exact_byte_overlays_preserving_syntax() {
        let mut job = highlight_code_for_file("let count = count + 1;", "demo.rs", IdeThemePreset::ForgeDark, 13.0);
        let bg = Color32::from_rgba_unmultiplied(100, 180, 255, 60);
        let ul = egui::Stroke::new(1.5_f32, Color32::RED);
        apply_layout_overlays(
            &mut job,
            &[
                HighlightOverlay { byte_range: 4..9, background: Some(bg), underline: None },
                HighlightOverlay { byte_range: 12..17, background: Some(bg), underline: Some(ul) },
            ],
        );
        assert!(job.sections.iter().any(|s| s.byte_range == (4..9) && s.format.background == bg));
        assert!(job.sections.iter().any(|s| s.byte_range == (12..17) && s.format.underline == ul));
    }

    #[test]
    fn detects_polyglot_languages() {
        assert_eq!(HighlightLang::from_path("AccountService.cls"), HighlightLang::Apex);
        assert_eq!(HighlightLang::from_path("src/main.rs"), HighlightLang::Rust);
        assert_eq!(HighlightLang::from_path("card.js"), HighlightLang::JsTs);
        assert_eq!(HighlightLang::from_path("script.py"), HighlightLang::Python);
        assert_eq!(HighlightLang::from_path("server.go"), HighlightLang::Go);
        assert_eq!(HighlightLang::from_path("Claim.java"), HighlightLang::JavaCSharp);
        assert_eq!(HighlightLang::from_path("Program.cs"), HighlightLang::JavaCSharp);
        assert_eq!(HighlightLang::from_path("query.soql"), HighlightLang::Sql);
        assert_eq!(HighlightLang::from_path("schema.sql"), HighlightLang::Sql);
        assert_eq!(HighlightLang::from_path("ci.yml"), HighlightLang::Yaml);
        assert_eq!(HighlightLang::from_path("deploy.ps1"), HighlightLang::Shell);
        assert_eq!(HighlightLang::from_path("Demo.flow-meta.xml"), HighlightLang::XmlHtml);
        assert_eq!(HighlightLang::from_path("sfdx-project.json"), HighlightLang::Json);
        assert_eq!(HighlightLang::from_path("README.md"), HighlightLang::Markdown);
    }

    #[test]
    fn highlights_wave_one_languages() {
        let preset = IdeThemePreset::ForgeDark;
        let pal = SyntaxPalette::for_preset(preset);

        let py = highlight_code_for_file("# comment\ndef run(x): return True", "app.py", preset, 13.0);
        assert!(py.sections.iter().any(|s| s.format.color == pal.comment));
        assert!(py.sections.iter().any(|s| s.format.color == pal.keyword));

        let sql = highlight_code_for_file("-- query\nSELECT Id FROM Account LIMIT 10", "q.soql", preset, 13.0);
        assert!(sql.sections.iter().any(|s| s.format.color == pal.comment));
        assert!(sql.sections.iter().any(|s| s.format.color == pal.keyword));
        assert!(sql.sections.iter().any(|s| s.format.color == pal.number));

        let go = highlight_code_for_file("package main\nfunc run() {}", "main.go", preset, 13.0);
        assert!(go.sections.iter().any(|s| s.format.color == pal.keyword));

        let yml = highlight_code_for_file("# ci\nname: forge", "ci.yml", preset, 13.0);
        assert!(yml.sections.iter().any(|s| s.format.color == pal.comment));
        assert!(yml.sections.iter().any(|s| s.format.color == pal.tag_or_key));

        let sh = highlight_code_for_file("# shell\nexport FOO=1", "run.sh", preset, 13.0);
        assert!(sh.sections.iter().any(|s| s.format.color == pal.comment));
        assert!(sh.sections.iter().any(|s| s.format.color == pal.keyword));
    }

    #[test]
    fn highlights_apex_rust_json_and_xml_tokens() {
        let preset = IdeThemePreset::CobaltForge;
        let pal = SyntaxPalette::for_preset(preset);

        let apex = highlight_code_for_file("@isTest\npublic class Foo { String s = 'hi'; }", "Foo.cls", preset, 13.0);
        assert!(apex.sections.iter().any(|s| s.format.color == pal.annotation));
        assert!(apex.sections.iter().any(|s| s.format.color == pal.keyword));
        assert!(apex.sections.iter().any(|s| s.format.color == pal.string));

        let rs = highlight_code_for_file("#[test]\nfn demo() { println!(\"ok\"); }", "lib.rs", preset, 13.0);
        assert!(rs.sections.iter().any(|s| s.format.color == pal.annotation));
        assert!(rs.sections.iter().any(|s| s.format.color == pal.keyword));

        let json = highlight_code_for_file("{\"name\": \"bille\"}", "a.json", preset, 13.0);
        assert!(json.sections.iter().any(|s| s.format.color == pal.tag_or_key));
        assert!(json.sections.iter().any(|s| s.format.color == pal.string));

        let xml = highlight_code_for_file("<!-- hi --><Flow version=\"62\"/>", "a.xml", preset, 13.0);
        assert!(xml.sections.iter().any(|s| s.format.color == pal.comment));
        assert!(xml.sections.iter().any(|s| s.format.color == pal.tag_or_key));
        assert!(xml.sections.iter().any(|s| s.format.color == pal.annotation));
    }

    #[test]
    fn coalesces_adjacent_same_color_sections_without_dropping_text() {
        let code = "    alpha   beta + gamma\n    delta   epsilon\n";
        let job = highlight_code_for_file(code, "demo.cls", IdeThemePreset::CobaltForge, 13.0);
        assert_eq!(job.text, code);
        assert!(!job.sections.is_empty());
        let mut cursor = 0usize;
        for pair in job.sections.windows(2) {
            assert_eq!(pair[0].byte_range.start, cursor);
            assert_eq!(pair[0].byte_range.end, pair[1].byte_range.start);
            assert_ne!(
                pair[0].format.color, pair[1].format.color,
                "adjacent sections with identical color should be coalesced"
            );
            cursor = pair[1].byte_range.start;
        }
        assert_eq!(job.sections.last().unwrap().byte_range.end, code.len());
    }

    #[test]
    fn apply_layout_overlays_handles_unsorted_and_overlapping_ranges() {
        let code = "public class Foo { Integer x = 42; }";
        let mut job = highlight_code_for_file(code, "Foo.cls", IdeThemePreset::CobaltForge, 13.0);
        let bg1 = Color32::from_rgba_unmultiplied(80, 140, 220, 70);
        let bg2 = Color32::from_rgba_unmultiplied(220, 120, 60, 70);
        let ul = egui::Stroke::new(1.5_f32, Color32::YELLOW);
        // Intentionally out-of-order and nested/overlapping overlays
        apply_layout_overlays(
            &mut job,
            &[
                HighlightOverlay {
                    byte_range: 27..33, // "x = 42"
                    background: Some(bg2),
                    underline: None,
                },
                HighlightOverlay {
                    byte_range: 7..16, // "class Foo"
                    background: Some(bg1),
                    underline: Some(ul),
                },
                HighlightOverlay {
                    byte_range: 13..16, // "Foo" nested inside "class Foo"
                    background: None,
                    underline: Some(egui::Stroke::new(2.0_f32, Color32::RED)),
                },
            ],
        );
        assert_eq!(job.text, code);
        assert!(job.sections.iter().any(|s| s.byte_range == (7..12) && s.format.background == bg1));
        assert!(job.sections.iter().any(|s| s.byte_range == (13..16)
            && s.format.background == bg1
            && s.format.underline == egui::Stroke::new(2.0_f32, Color32::RED)));
        assert!(job.sections.iter().any(|s| s.byte_range.start >= 27
            && s.byte_range.end <= 33
            && s.format.background == bg2));
    }
}
