use eframe::egui::{self, Color32, FontFamily, TextFormat, text::LayoutJob};

#[derive(Clone, Copy)]
pub struct SyntaxPalette {
    pub plain: Color32,
    pub keyword: Color32,
    pub annotation: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub number: Color32,
}

impl SyntaxPalette {
    pub fn dark() -> Self {
        Self {
            plain: Color32::from_rgb(0xDF, 0xE2, 0xEB),
            keyword: Color32::from_rgb(0xFF, 0x7B, 0x72),
            annotation: Color32::from_rgb(0x79, 0xC0, 0xFF),
            string: Color32::from_rgb(0xA5, 0xD6, 0xFF),
            comment: Color32::from_rgb(0x8B, 0x94, 0x9E),
            number: Color32::from_rgb(0xF2, 0xCC, 0x60),
        }
    }

    pub fn light() -> Self {
        Self {
            plain: Color32::from_rgb(31, 41, 55),
            keyword: Color32::from_rgb(37, 99, 235),
            annotation: Color32::from_rgb(180, 83, 9),
            string: Color32::from_rgb(21, 128, 61),
            comment: Color32::from_rgb(107, 114, 128),
            number: Color32::from_rgb(194, 65, 12),
        }
    }
}

const KEYWORDS: &[&str] = &[
    "public", "private", "global", "protected", "class", "interface", "enum", "extends",
    "implements", "with", "without", "sharing", "static", "final", "void", "return",
    "if", "else", "for", "while", "try", "catch", "finally", "throw", "new", "true",
    "false", "null", "trigger", "on", "before", "after", "insert", "update", "delete",
    "import", "export", "const", "let", "async", "await", "function", "from",
    "String", "Integer", "Boolean", "Id", "List", "Set", "Map", "SObject", "Account",
    "Contact", "Database", "System", "Test",
];

pub fn highlight_code(code: &str, dark_mode: bool, font_size: f32) -> LayoutJob {
    let palette = if dark_mode {
        SyntaxPalette::dark()
    } else {
        SyntaxPalette::light()
    };
    let mut job = LayoutJob::default();
    let font_id = egui::FontId::new(font_size, FontFamily::Monospace);

    let push = |job: &mut LayoutJob, text: &str, color: Color32| {
        if !text.is_empty() {
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color,
                    ..Default::default()
                },
            );
        }
    };

    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &code[i..];

        // Line comment
        if rest.starts_with("//") {
            let end = rest.find('\n').map(|p| i + p).unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // Block comment
        if rest.starts_with("/*") {
            let end = rest
                .find("*/")
                .map(|p| i + p + 2)
                .unwrap_or(bytes.len());
            push(&mut job, &code[i..end], palette.comment);
            i = end;
            continue;
        }

        // Strings ('...' or "...")
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            let quote = bytes[i];
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote || bytes[j] == b'\n' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            push(&mut job, &code[i..j], palette.string);
            i = j;
            continue;
        }

        // Apex Annotations (@AuraEnabled, @isTest, etc.)
        if bytes[i] == b'@' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            push(&mut job, &code[i..j], palette.annotation);
            i = j;
            continue;
        }

        // Identifiers / Keywords
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let word = &code[i..j];
            let color = if KEYWORDS.contains(&word) {
                palette.keyword
            } else {
                palette.plain
            };
            push(&mut job, word, color);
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

        // Single UTF-8 char
        let ch_len = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        push(&mut job, &code[i..i + ch_len], palette.plain);
        i += ch_len;
    }

    job
}
