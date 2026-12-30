use crate::workspace::WorkspaceFile;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverageEntry {
    pub name: String,
    pub covered_lines: usize,
    pub uncovered_lines: usize,
    pub percent: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassLineCoverage {
    pub covered: std::collections::HashSet<usize>,
    pub uncovered: std::collections::HashSet<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ApexTestLevel {
    #[default]
    RunLocalTests,
    RunSpecifiedTests,
    RunAllTestsInOrg,
}

impl ApexTestLevel {
    pub fn cli_value(self) -> &'static str {
        match self {
            Self::RunLocalTests => "RunLocalTests",
            Self::RunSpecifiedTests => "RunSpecifiedTests",
            Self::RunAllTestsInOrg => "RunAllTestsInOrg",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RunLocalTests => "LocalTests",
            Self::RunSpecifiedTests => "Specified",
            Self::RunAllTestsInOrg => "AllInOrg",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::RunLocalTests => Self::RunSpecifiedTests,
            Self::RunSpecifiedTests => Self::RunAllTestsInOrg,
            Self::RunAllTestsInOrg => Self::RunLocalTests,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestFailureKind {
    CompileOrDeploy,
    LimitsOrTimeout,
    Assertion,
    RuntimeException,
}

impl TestFailureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::CompileOrDeploy => "Compile/Deploy",
            Self::LimitsOrTimeout => "Limits/Timeout",
            Self::Assertion => "Assertion",
            Self::RuntimeException => "Runtime",
        }
    }
}

pub fn classify_test_failure(message: &str, stack_trace: &str) -> TestFailureKind {
    let combined = format!("{message}\n{stack_trace}").to_lowercase();
    if combined.contains("compile")
        || combined.contains("invalid type")
        || combined.contains("method does not exist")
        || combined.contains("variable does not exist")
        || combined.contains("not deployed")
        || combined.contains("dependent class is invalid")
    {
        TestFailureKind::CompileOrDeploy
    } else if combined.contains("limitexception")
        || combined.contains("too many soql")
        || combined.contains("cpu time limit")
        || combined.contains("heap size")
        || combined.contains("timed out")
        || combined.contains("timeout")
    {
        TestFailureKind::LimitsOrTimeout
    } else if combined.contains("assert")
        || combined.contains("expected:")
        || combined.contains("assertion failed")
    {
        TestFailureKind::Assertion
    } else {
        TestFailureKind::RuntimeException
    }
}

/// Parses a Salesforce or JS stack trace into `(class_or_file_stem, 1_based_line)`.
pub fn parse_stack_trace_location(stack_trace: &str, message: &str) -> Option<(String, usize)> {
    for src in [stack_trace, message] {
        for line in src.lines() {
            let trimmed = line.trim();
            // Apex format: `Class.MyClass.myMethod: line 42, column 1` or `Trigger.MyTrigger: line 12, column 1`
            if let Some(line_idx) = trimmed.find(": line ") {
                let target_part = &trimmed[..line_idx];
                let after = &trimmed[line_idx + 7..];
                let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(line_no) = digits.parse::<usize>() {
                    let parts: Vec<&str> = target_part.split('.').collect();
                    let cls = if (parts.first() == Some(&"Class") || parts.first() == Some(&"Trigger"))
                        && parts.len() >= 2
                    {
                        parts[1]
                    } else if let Some(first) = parts.first() {
                        first
                    } else {
                        continue;
                    };
                    if !cls.is_empty() {
                        return Some((cls.to_string(), line_no.max(1)));
                    }
                }
            }
            // Generic `File.cls:42` or `foo.test.js:42:10`
            for token in trimmed.split_whitespace() {
                let clean = token.trim_matches(|c: char| c == '(' || c == ')' || c == ',');
                if let Some((file_part, rest)) = clean.split_once(':') {
                    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Ok(line_no) = digits.parse::<usize>()
                        && (file_part.contains('.') || file_part.contains('/') || file_part.contains('\\'))
                    {
                        let stem = Path::new(file_part)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(file_part);
                        if !stem.is_empty() {
                            return Some((stem.to_string(), line_no.max(1)));
                        }
                    }
                }
            }
        }
    }
    None
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogicalTestSuite {
    pub id: String,
    pub name: String,
    /// Class names, `Class.Method` targets, or relative path substrings.
    pub targets: Vec<String>,
}

pub fn load_logical_suites(root: &Path) -> Vec<LogicalTestSuite> {
    let path = root.join(".bille").join("test-suites.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_logical_suites(root: &Path, suites: &[LogicalTestSuite]) -> Result<(), String> {
    let dir = root.join(".bille");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(suites).map_err(|e| e.to_string())?;
    fs::write(dir.join("test-suites.json"), json).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestRunSnapshot {
    pub timestamp_unix: u64,
    pub suite_name: String,
    pub passed: usize,
    pub failed: usize,
    pub duration_ms: u64,
    pub coverage_percent: Option<f32>,
    pub statuses: HashMap<String, TestStatus>,
}

pub fn load_test_history(root: &Path) -> Vec<TestRunSnapshot> {
    let path = root.join(".bille").join("test-history.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_test_history(root: &Path, history: &[TestRunSnapshot]) -> Result<(), String> {
    let dir = root.join(".bille");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let capped: Vec<&TestRunSnapshot> = history.iter().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect();
    let json = serde_json::to_string_pretty(&capped).map_err(|e| e.to_string())?;
    fs::write(dir.join("test-history.json"), json).map_err(|e| e.to_string())
}

pub fn compute_regressions(prev: Option<&TestRunSnapshot>, suites: &[TestSuiteGroup]) -> HashSet<String> {
    let mut regressions = HashSet::new();
    let Some(prev) = prev else {
        return regressions;
    };
    for s in suites {
        for t in &s.tests {
            if t.status == TestStatus::Failed && prev.statuses.get(&t.id) == Some(&TestStatus::Passed) {
                regressions.insert(t.id.clone());
            }
        }
    }
    regressions
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OrgSyncStatus {
    #[default]
    Unknown,
    Synced,
    LocalOnly,
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn export_junit_xml(suites: &[TestSuiteGroup]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n");
    for s in suites {
        let (_, failed, total) = s.counts();
        let skipped = s.tests.iter().filter(|t| t.status == TestStatus::Skipped).count();
        let total_sec: f64 = s.tests.iter().map(|t| t.duration_ms as f64 / 1000.0).sum();
        out.push_str(&format!(
            "  <testsuite name=\"{}\" tests=\"{total}\" failures=\"{failed}\" skipped=\"{skipped}\" time=\"{total_sec:.3}\">\n",
            xml_escape(&s.name)
        ));
        for t in &s.tests {
            let sec = t.duration_ms as f64 / 1000.0;
            out.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}\" time=\"{sec:.3}\"",
                xml_escape(&t.suite_name),
                xml_escape(&t.name)
            ));
            if t.status == TestStatus::Failed {
                out.push_str(">\n");
                out.push_str(&format!(
                    "      <failure message=\"{}\">{}</failure>\n",
                    xml_escape(&t.message),
                    xml_escape(&t.stack_trace)
                ));
                out.push_str("    </testcase>\n");
            } else if t.status == TestStatus::Skipped {
                out.push_str(">\n      <skipped/>\n    </testcase>\n");
            } else {
                out.push_str("/>\n");
            }
        }
        out.push_str("  </testsuite>\n");
    }
    out.push_str("</testsuites>\n");
    out
}

pub fn export_results_json(suites: &[TestSuiteGroup], coverage: &[CoverageEntry]) -> String {
    #[derive(Serialize)]
    struct ExportTest<'a> {
        id: &'a str,
        suite: &'a str,
        name: &'a str,
        framework: TestFramework,
        status: TestStatus,
        duration_ms: u64,
        message: &'a str,
        stack_trace: &'a str,
    }
    #[derive(Serialize)]
    struct ExportPayload<'a> {
        tests: Vec<ExportTest<'a>>,
        coverage: &'a [CoverageEntry],
    }
    let tests = suites
        .iter()
        .flat_map(|s| {
            s.tests.iter().map(|t| ExportTest {
                id: &t.id,
                suite: &t.suite_name,
                name: &t.name,
                framework: t.framework,
                status: t.status,
                duration_ms: t.duration_ms,
                message: &t.message,
                stack_trace: &t.stack_trace,
            })
        })
        .collect();
    serde_json::to_string_pretty(&ExportPayload { tests, coverage }).unwrap_or_else(|_| "{}".to_string())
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

    #[test]
    fn parses_apex_stack_trace_and_classifies_failures() {
        let loc = parse_stack_trace_location("Class.AccountServiceTest.createsAccount: line 42, column 1", "");
        assert_eq!(loc, Some(("AccountServiceTest".to_string(), 42)));
        assert_eq!(
            classify_test_failure("System.AssertException: Assertion Failed", ""),
            TestFailureKind::Assertion
        );
        assert_eq!(
            classify_test_failure("System.LimitException: Too many SOQL queries: 101", ""),
            TestFailureKind::LimitsOrTimeout
        );
    }

    #[test]
    fn exports_junit_xml_with_failures() {
        let mut suite = parse_apex_test_file(
            "classes/DemoTest.cls",
            "@isTest\nclass DemoTest { @isTest static void t1() {} }",
        )
        .unwrap();
        suite.tests[0].status = TestStatus::Failed;
        suite.tests[0].message = "Expected 1, got 2".into();
        let xml = export_junit_xml(&[suite]);
        assert!(xml.contains("<testsuite name=\"DemoTest\" tests=\"1\" failures=\"1\""));
        assert!(xml.contains("<failure message=\"Expected 1, got 2\">"));
    }
}
