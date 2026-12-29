use crate::workspace::WorkspaceFile;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TestFramework {
    Apex,
    LwcJest,
    VitestJest,
    Cargo,
}

impl TestFramework {
    pub fn label(self) -> &'static str {
        match self {
            Self::Apex => "APEX",
            Self::LwcJest => "LWC-JEST",
            Self::VitestJest => "VITEST/JEST",
            Self::Cargo => "CARGO",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestStatus {
    Pending,
    Running,
    Passed,
    Failed,
    Skipped,
}

impl TestStatus {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Pending => "○",
            Self::Running => "◐",
            Self::Passed => "✓",
            Self::Failed => "✕",
            Self::Skipped => "–",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TestCaseNode {
    pub id: String,
    pub name: String,
    pub suite_name: String,
    pub rel_path: String,
    pub line: usize,
    pub framework: TestFramework,
    pub status: TestStatus,
    pub duration_ms: u64,
    pub message: String,
    pub stack_trace: String,
}

#[derive(Clone, Debug)]
pub struct TestSuiteGroup {
    pub name: String,
    pub rel_path: String,
    pub framework: TestFramework,
    pub tests: Vec<TestCaseNode>,
}

impl TestSuiteGroup {
    pub fn counts(&self) -> (usize, usize, usize) {
        let passed = self.tests.iter().filter(|t| t.status == TestStatus::Passed).count();
        let failed = self.tests.iter().filter(|t| t.status == TestStatus::Failed).count();
        let total = self.tests.len();
        (passed, failed, total)
    }
}

#[derive(Clone, Debug)]
pub struct CoverageEntry {
    pub name: String,
    pub covered_lines: usize,
    pub uncovered_lines: usize,
    pub percent: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassLineCoverage {
    pub covered: std::collections::HashSet<usize>,
    pub uncovered: std::collections::HashSet<usize>,
}

impl ClassLineCoverage {
    pub fn percent(&self) -> f32 {
        let total = self.covered.len() + self.uncovered.len();
        if total == 0 {
            0.0
        } else {
            (self.covered.len() as f32 / total as f32) * 100.0
        }
    }
}

pub fn format_uncovered_ranges(uncovered: &std::collections::HashSet<usize>) -> String {
    if uncovered.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<usize> = uncovered.iter().copied().collect();
    sorted.sort_unstable();
    let mut ranges = Vec::new();
    let mut start = sorted[0];
    let mut end = sorted[0];
    for &ln in &sorted[1..] {
        if ln == end + 1 {
            end = ln;
        } else {
            if start == end {
                ranges.push(start.to_string());
            } else {
                ranges.push(format!("{start}-{end}"));
            }
            start = ln;
            end = ln;
        }
    }
    if start == end {
        ranges.push(start.to_string());
    } else {
        ranges.push(format!("{start}-{end}"));
    }
    ranges.join(", ")
}

/// Discovers unit test suites locally across Apex (`@isTest`), LWC Jest (`__tests__/*.test.js`),
/// Vitest/Jest (`*.test.ts`/`*.spec.ts`/`*.test.js`), and Rust (`#[test]`).
pub fn discover_workspace_tests(root: &Path, files: &[WorkspaceFile]) -> Vec<TestSuiteGroup> {
    let mut suites = Vec::new();
    for file in files {
        let abs = root.join(&file.rel_path);
        let lower = file.rel_path.to_lowercase();
        if lower.ends_with(".cls") {
            if let Ok(content) = fs::read_to_string(&abs)
                && let Some(group) = parse_apex_test_file(&file.rel_path, &content) {
                    suites.push(group);
                }
        } else if lower.ends_with(".test.js")
            || lower.ends_with(".test.ts")
            || lower.ends_with(".spec.js")
            || lower.ends_with(".spec.ts")
        {
            if let Ok(content) = fs::read_to_string(&abs) {
                let fw = if lower.contains("lwc") || lower.contains("__tests__") && lower.ends_with(".test.js") {
                    TestFramework::LwcJest
                } else {
                    TestFramework::VitestJest
                };
                if let Some(group) = parse_js_test_file(&file.rel_path, &content, fw) {
                    suites.push(group);
                }
            }
        } else if lower.ends_with(".rs")
            && let Ok(content) = fs::read_to_string(&abs)
                && let Some(group) = parse_rust_test_file(&file.rel_path, &content) {
                    suites.push(group);
                }
    }
    suites.sort_by_key(|a| a.name.to_lowercase());
    suites
}

pub fn parse_apex_test_file(rel_path: &str, content: &str) -> Option<TestSuiteGroup> {
    let lower_all = content.to_lowercase();
    if !lower_all.contains("@istest") && !lower_all.contains("testmethod") {
        return None;
    }
    let class_name = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ApexTest")
        .to_string();

    let mut tests = Vec::new();
    let mut pending_istest = false;
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        let lower = trimmed.to_lowercase();
        if lower.contains("@istest") {
            pending_istest = true;
            // Handle inline `@isTest static void foo()`
            if lower.contains("void ")
                && let Some(method) = extract_apex_method_name(trimmed) {
                    tests.push(make_node(
                        format!("{class_name}.{method}"),
                        method,
                        &class_name,
                        rel_path,
                        idx + 1,
                        TestFramework::Apex,
                    ));
                    pending_istest = false;
                }
            continue;
        }
        if (pending_istest || lower.contains("testmethod")) && lower.contains("void ") && !lower.contains("class ") {
            if let Some(method) = extract_apex_method_name(trimmed) {
                tests.push(make_node(
                    format!("{class_name}.{method}"),
                    method,
                    &class_name,
                    rel_path,
                    idx + 1,
                    TestFramework::Apex,
                ));
                pending_istest = false;
            }
        } else if !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with('@') && trimmed.contains('{') {
            pending_istest = false;
        }
    }

    if tests.is_empty() {
        return None;
    }
    Some(TestSuiteGroup {
        name: class_name,
        rel_path: rel_path.to_string(),
        framework: TestFramework::Apex,
        tests,
    })
}

fn extract_apex_method_name(line: &str) -> Option<String> {
    let void_pos = line.to_lowercase().find("void ")?;
    let after_void = line[void_pos + 5..].trim_start();
    let end = after_void.find('(')?;
    let name = after_void[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

pub fn parse_js_test_file(rel_path: &str, content: &str, framework: TestFramework) -> Option<TestSuiteGroup> {
    let suite_name = Path::new(rel_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path)
        .to_string();
    let mut tests = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim_start();
        for prefix in ["it(", "it.only(", "test(", "test.only("] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                if let Some(name) = extract_quoted_string(rest.trim_start()) {
                    tests.push(make_node(
                        format!("{rel_path}::{name}"),
                        name,
                        &suite_name,
                        rel_path,
                        idx + 1,
                        framework,
                    ));
                }
                break;
            }
        }
    }
    if tests.is_empty() {
        return None;
    }
    Some(TestSuiteGroup {
        name: suite_name,
        rel_path: rel_path.to_string(),
        framework,
        tests,
    })
}

pub fn parse_rust_test_file(rel_path: &str, content: &str) -> Option<TestSuiteGroup> {
    if !content.contains("#[test]") {
        return None;
    }
    let suite_name = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path)
        .to_string();
    let mut tests = Vec::new();
    let mut pending_test = false;
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed == "#[test]" || trimmed.starts_with("#[test]") {
            pending_test = true;
            continue;
        }
        if pending_test {
            if let Some(rest) = trimmed.strip_prefix("fn ") {
                if let Some(end) = rest.find('(') {
                    let name = rest[..end].trim().to_string();
                    tests.push(make_node(
                        format!("{suite_name}::{name}"),
                        name,
                        &suite_name,
                        rel_path,
                        idx + 1,
                        TestFramework::Cargo,
                    ));
                    pending_test = false;
                }
            } else if !trimmed.starts_with("#[") && !trimmed.is_empty() {
                pending_test = false;
            }
        }
    }
    if tests.is_empty() {
        return None;
    }
    Some(TestSuiteGroup {
        name: suite_name,
        rel_path: rel_path.to_string(),
        framework: TestFramework::Cargo,
        tests,
    })
}

fn extract_quoted_string(s: &str) -> Option<String> {
    let quote = s.chars().next()?;
    if quote != '\'' && quote != '"' && quote != '`' {
        return None;
    }
    let rest = &s[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn make_node(
    id: String,
    name: String,
    suite_name: &str,
    rel_path: &str,
    line: usize,
    framework: TestFramework,
) -> TestCaseNode {
    TestCaseNode {
        id,
        name,
        suite_name: suite_name.to_string(),
        rel_path: rel_path.to_string(),
        line,
        framework,
        status: TestStatus::Pending,
        duration_ms: 0,
        message: String::new(),
        stack_trace: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_apex_test_methods() {
        let src = r#"
@isTest
private class AccountServiceTest {
    @isTest
    static void createsAccount() {
        System.assert(true);
    }

    static testMethod void legacyTestMethod() {
        System.assert(true);
    }
}
"#;
        let suite = parse_apex_test_file("force-app/main/default/classes/AccountServiceTest.cls", src).unwrap();
        assert_eq!(suite.name, "AccountServiceTest");
        assert_eq!(suite.tests.len(), 2);
        assert_eq!(suite.tests[0].name, "createsAccount");
        assert_eq!(suite.tests[0].line, 5);
        assert_eq!(suite.tests[1].name, "legacyTestMethod");
    }

    #[test]
    fn discovers_js_and_rust_tests() {
        let js = r#"
describe('ModelRouter', () => {
  it('routes balanced profile', () => {});
  test("escalates on retry", () => {});
});
"#;
        let js_suite = parse_js_test_file("test/modelRouter.test.ts", js, TestFramework::VitestJest).unwrap();
        assert_eq!(js_suite.tests.len(), 2);
        assert_eq!(js_suite.tests[0].name, "routes balanced profile");
        assert_eq!(js_suite.tests[1].name, "escalates on retry");

        let rs = "#[test]\nfn works_fine() {}\n";
        let rs_suite = parse_rust_test_file("src/demo.rs", rs).unwrap();
        assert_eq!(rs_suite.tests.len(), 1);
        assert_eq!(rs_suite.tests[0].name, "works_fine");
    }

    #[test]
    fn formats_uncovered_line_ranges_compactly() {
        let mut cov = ClassLineCoverage::default();
        cov.covered.extend([10, 11]);
        cov.uncovered.extend([12, 13, 14, 20, 25, 26]);
        assert_eq!(format_uncovered_ranges(&cov.uncovered), "12-14, 20, 25-26");
        assert!((cov.percent() - 25.0).abs() < 0.01);
    }
}
