use crate::sf_api::{sf_api, url_encode};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SObjectSummary {
    pub name: String,
    pub label: String,
    pub custom: bool,
    pub queryable: bool,
    pub createable: bool,
    pub updateable: bool,
    pub deletable: bool,
    pub key_prefix: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ApiEndpointItem {
    pub id: String,
    pub is_custom: bool,
    pub category: String,
    pub name: String,
    pub method: String,
    pub path: String,
    pub description: String,
    pub sobject_name: Option<String>,
    pub class_name: Option<String>,
    pub file_path: Option<String>,
    pub line_number: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatformEventInfo {
    pub name: String,
    pub label: String,
    pub custom: bool,
    pub channel: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatformEventFieldInfo {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub required: bool,
    pub nillable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedSoqlQuery {
    pub name: String,
    pub soql: String,
    pub use_tooling: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct CliCommandTemplate {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub args: &'static [&'static str],
}

pub const SF_CLI_TEMPLATES: &[CliCommandTemplate] = &[
    CliCommandTemplate {
        id: "org-display",
        label: "sf org display",
        description: "Show org details, instance URL & API version",
        args: &["org", "display"],
    },
    CliCommandTemplate {
        id: "org-open",
        label: "sf org open",
        description: "Open target org in default browser",
        args: &["org", "open"],
    },
    CliCommandTemplate {
        id: "org-list",
        label: "sf org list",
        description: "List all authenticated Salesforce orgs",
        args: &["org", "list"],
    },
    CliCommandTemplate {
        id: "apex-list-log",
        label: "sf apex list log",
        description: "List recent Apex debug logs in target org",
        args: &["apex", "list", "log"],
    },
    CliCommandTemplate {
        id: "apex-run-test",
        label: "sf apex run test --test-level RunLocalTests",
        description: "Run all local Apex tests synchronously",
        args: &["apex", "run", "test", "--test-level", "RunLocalTests", "--synchronous"],
    },
    CliCommandTemplate {
        id: "project-deploy-validate",
        label: "sf project deploy validate (active file)",
        description: "Validate active file deployment without saving",
        args: &["project", "deploy", "validate"],
    },
    CliCommandTemplate {
        id: "limits-api",
        label: "sf limits api display",
        description: "Show remaining org API & governor limits",
        args: &["limits", "api", "display"],
    },
    CliCommandTemplate {
        id: "sobject-list",
        label: "sf sobject list --sobject all",
        description: "List all SObjects in target org",
        args: &["sobject", "list", "--sobject", "all"],
    },
];

pub fn load_soql_library(root: &Path) -> Vec<SavedSoqlQuery> {
    let path = root.join(".billes-ide").join("soql-library.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_soql_library(root: &Path, items: &[SavedSoqlQuery]) -> Result<(), String> {
    let dir = root.join(".billes-ide");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("soql-library.json");
    let body = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| e.to_string())
}

/// Scans Apex classes for `@RestResource(urlMapping='/...')` endpoints.
#[allow(dead_code)]
pub fn discover_apex_rest_endpoints(root: &Path) -> Vec<String> {
    let mut endpoints = vec![
        "/services/data/v62.0/limits".to_string(),
        "/services/data/v62.0/sobjects".to_string(),
        "/services/data/v62.0/query?q=SELECT+Id,Name+FROM+Account+LIMIT+10".to_string(),
        "/services/data/v62.0/search?q=FIND+{Acme}".to_string(),
    ];
    let Ok(re) = Regex::new(r#"@RestResource\s*\(\s*urlMapping\s*=\s*'([^']+)'"#) else {
        return endpoints;
    };
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        if entry.path().extension().and_then(|e| e.to_str()) != Some("cls") {
            continue;
        }
        if let Ok(src) = fs::read_to_string(entry.path()) {
            for cap in re.captures_iter(&src) {
                if let Some(m) = cap.get(1) {
                    let ep = format!("/services/apexrest{}", m.as_str());
                    if !endpoints.contains(&ep) {
                        endpoints.push(ep);
                    }
                }
            }
        }
    }
    endpoints
}

pub fn discover_platform_events_in_workspace(root: &Path) -> Vec<String> {
    let mut events = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with("__e.object-meta.xml") {
            let api = name.trim_end_matches(".object-meta.xml").to_string();
            if !events.contains(&api) {
                events.push(api);
            }
        }
    }
    events.sort();
    events
}

pub fn fetch_org_sobject_names(org: &str) -> Result<Vec<String>, String> {
    let json = sf_api().rest_json(org, "GET", "sobjects/", None)?;
    let mut names: Vec<String> = json
        .get("sobjects")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.get("name").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    Ok(names)
}

pub fn fetch_org_sobject_summaries(org: &str) -> Result<Vec<SObjectSummary>, String> {
    let json = sf_api().rest_json(org, "GET", "sobjects/", None)?;
    let mut list: Vec<SObjectSummary> = json
        .get("sobjects")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let name = s.get("name").and_then(|v| v.as_str())?.to_string();
                    let label = s
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&name)
                        .to_string();
                    Some(SObjectSummary {
                        name,
                        label,
                        custom: s.get("custom").and_then(|v| v.as_bool()).unwrap_or(false),
                        queryable: s.get("queryable").and_then(|v| v.as_bool()).unwrap_or(false),
                        createable: s.get("createable").and_then(|v| v.as_bool()).unwrap_or(false),
                        updateable: s.get("updateable").and_then(|v| v.as_bool()).unwrap_or(false),
                        deletable: s.get("deletable").and_then(|v| v.as_bool()).unwrap_or(false),
                        key_prefix: s
                            .get("keyPrefix")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

pub fn fetch_org_root_resources(org: &str) -> Result<Vec<(String, String)>, String> {
    let json = sf_api().rest_json(org, "GET", "", None)?;
    let mut list: Vec<(String, String)> = json
        .as_object()
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|p| (k.clone(), p.to_string())))
                .collect()
        })
        .unwrap_or_default();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(list)
}

pub fn discover_custom_rest_endpoints_full(root: &Path, org: &str) -> Vec<ApiEndpointItem> {
    let mut items = Vec::new();
    let re_res = Regex::new(r#"(?i)@RestResource\s*\(\s*urlMapping\s*=\s*['"]([^'"]+)['"]\s*\)"#).ok();
    let re_http = Regex::new(r#"(?i)@(HttpGet|HttpPost|HttpPut|HttpPatch|HttpDelete)\b"#).ok();
    if let (Some(re_r), Some(re_h)) = (re_res, re_http) {
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            if entry.path().extension().and_then(|e| e.to_str()) != Some("cls") {
                continue;
            }
            if let Ok(src) = fs::read_to_string(entry.path())
                && let Some(cap) = re_r.captures(&src)
            {
                let mapping = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                let norm = if mapping.starts_with('/') {
                    mapping.to_string()
                } else {
                    format!("/{mapping}")
                };
                let cls = entry
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("ApexRest")
                    .to_string();
                let rel = entry
                    .path()
                    .strip_prefix(root)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                for h in re_h.captures_iter(&src) {
                    let ann = h.get(1).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
                    let method = match ann.as_str() {
                        "httppost" => "POST",
                        "httpput" => "PUT",
                        "httppatch" => "PATCH",
                        "httpdelete" => "DELETE",
                        _ => "GET",
                    };
                    let full_path = format!("/services/apexrest{norm}");
                    let line_no = h
                        .get(0)
                        .map(|m| src[..m.start()].lines().count().max(1))
                        .unwrap_or(1);
                    items.push(ApiEndpointItem {
                        id: format!("custom:{cls}:{method}:{full_path}"),
                        is_custom: true,
                        category: "Custom @RestResource".to_string(),
                        name: format!("{cls} ({method})"),
                        method: method.to_string(),
                        path: full_path,
                        description: format!("Apex @RestResource in {rel}:{line_no}"),
                        sobject_name: None,
                        class_name: Some(cls.clone()),
                        file_path: Some(rel.clone()),
                        line_number: Some(line_no),
                    });
                }
            }
        }
    }

    // Also discover from org via SOSL/SOQL if connected
    if !org.trim().is_empty()
        && let Ok(res) = sf_api().soql_query(
            org,
            "SELECT Id, Name, Body FROM ApexClass WHERE Status = 'Active' LIMIT 200",
            false,
        )
    {
        let re_r = Regex::new(r#"(?i)@RestResource\s*\(\s*urlMapping\s*=\s*['"]([^'"]+)['"]\s*\)"#).ok();
        let re_h = Regex::new(r#"(?i)@(HttpGet|HttpPost|HttpPut|HttpPatch|HttpDelete)\b"#).ok();
        if let (Some(re_r), Some(re_h)) = (re_r, re_h) {
            for row in res.rows {
                let name = row.get(1).cloned().unwrap_or_default();
                let body = row.get(2).cloned().unwrap_or_default();
                if let Some(cap) = re_r.captures(&body) {
                    let mapping = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                    let norm = if mapping.starts_with('/') {
                        mapping.to_string()
                    } else {
                        format!("/{mapping}")
                    };
                    let full_path = format!("/services/apexrest{norm}");
                    for h in re_h.captures_iter(&body) {
                        let ann = h.get(1).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
                        let method = match ann.as_str() {
                            "httppost" => "POST",
                            "httpput" => "PUT",
                            "httppatch" => "PATCH",
                            "httpdelete" => "DELETE",
                            _ => "GET",
                        };
                        let id = format!("custom:{name}:{method}:{full_path}");
                        if !items.iter().any(|x| x.id == id) {
                            items.push(ApiEndpointItem {
                                id,
                                is_custom: true,
                                category: "Custom @RestResource".to_string(),
                                name: format!("{name} ({method})"),
                                method: method.to_string(),
                                path: full_path.clone(),
                                description: format!("Org @RestResource class {name}"),
                                sobject_name: None,
                                class_name: Some(name.clone()),
                                file_path: None,
                                line_number: None,
                            });
                        }
                    }
                }
            }
        }
    }
    items
}

pub fn build_standard_endpoints(
    api_ver: &str,
    active_sobject: &str,
    root_resources: &[(String, String)],
    all_sobjects: &[SObjectSummary],
) -> Vec<(&'static str, Vec<ApiEndpointItem>)> {
    let ver = if api_ver.trim().is_empty() || api_ver.eq_ignore_ascii_case("latest") {
        "v62.0"
    } else if api_ver.starts_with('v') {
        api_ver
    } else {
        "v62.0"
    };
    let base = format!("/services/data/{ver}");
    let sobj = if active_sobject.trim().is_empty() { "Account" } else { active_sobject.trim() };

    let mk = |cat: &str, id: &str, method: &str, path: String, name: &str, desc: &str| ApiEndpointItem {
        id: id.to_string(),
        is_custom: false,
        category: cat.to_string(),
        name: name.to_string(),
        method: method.to_string(),
        path,
        description: desc.to_string(),
        sobject_name: Some(sobj.to_string()),
        class_name: None,
        file_path: None,
        line_number: None,
    };

    let cat1 = vec![
        mk("limits", "lim-1", "GET", format!("{base}/limits"), "Org API & Governor Limits", "View current daily API usage & limits"),
        mk("limits", "lim-2", "GET", "/services/data/".to_string(), "Available API Versions", "List all Salesforce REST API versions"),
        mk("limits", "lim-3", "GET", format!("{base}/"), "REST API Root Resources", "Discover all root REST resources on org"),
        mk("limits", "lim-4", "GET", format!("{base}/theme"), "Lightning Theme Metadata", "Fetch active org theme colors & icons"),
        mk("limits", "lim-5", "GET", format!("{base}/tabs"), "App Tabs", "List available tabs in org"),
        mk("limits", "lim-6", "GET", format!("{base}/appMenu/AppSwitcher"), "App Switcher Menu", "List Lightning apps in App Launcher"),
        mk("limits", "lim-7", "GET", format!("{base}/recent"), "Recently Viewed Items", "Recent records viewed by current user"),
        mk("limits", "lim-8", "GET", format!("{base}/quickActions"), "Global Quick Actions", "List global quick actions"),
    ];

    let cat2 = vec![
        mk("sobject", "sobj-1", "GET", format!("{base}/sobjects/{sobj}/describe"), &format!("Describe {sobj}"), &format!("Full field & relationship metadata for {sobj}")),
        mk("sobject", "sobj-2", "GET", format!("{base}/sobjects/{sobj}"), &format!("Get {sobj} Metadata"), &format!("Recent items & URLs for {sobj}")),
        mk("sobject", "sobj-3", "POST", format!("{base}/sobjects/{sobj}"), &format!("Create {sobj}"), &format!("Insert a new {sobj} record")),
        mk("sobject", "sobj-4", "GET", format!("{base}/sobjects/{sobj}/{{id}}"), &format!("Get {sobj} by ID"), &format!("Retrieve a single {sobj} record by ID")),
        mk("sobject", "sobj-5", "PATCH", format!("{base}/sobjects/{sobj}/{{id}}"), &format!("Update {sobj}"), &format!("Update an existing {sobj} record by ID")),
        mk("sobject", "sobj-6", "DELETE", format!("{base}/sobjects/{sobj}/{{id}}"), &format!("Delete {sobj}"), &format!("Delete a {sobj} record by ID")),
        mk("sobject", "sobj-7", "PATCH", format!("{base}/sobjects/{sobj}/{{externalIdField}}/{{value}}"), &format!("Upsert {sobj} by ExtId"), &format!("Upsert {sobj} using an external ID field")),
        mk("sobject", "sobj-8", "GET", format!("{base}/query/?q=SELECT+Id,Name+FROM+{sobj}+LIMIT+20"), &format!("Query {sobj} (Top 20)"), &format!("Execute SOQL query on {sobj}")),
        mk("sobject", "sobj-9", "GET", format!("{base}/sobjects/{sobj}/deleted/?start=2026-01-01T00:00:00Z&end=2026-12-31T00:00:00Z"), &format!("Deleted {sobj} Records"), "Get deleted record IDs in date range"),
        mk("sobject", "sobj-10", "GET", format!("{base}/sobjects/{sobj}/updated/?start=2026-01-01T00:00:00Z&end=2026-12-31T00:00:00Z"), &format!("Updated {sobj} Records"), "Get updated record IDs in date range"),
        mk("sobject", "sobj-11", "GET", format!("{base}/sobjects/{sobj}/listviews"), &format!("{sobj} List Views"), &format!("List all list views for {sobj}")),
        mk("sobject", "sobj-12", "GET", format!("{base}/sobjects/{sobj}/describe/compactLayouts"), &format!("{sobj} Compact Layouts"), "Describe compact layouts"),
        mk("sobject", "sobj-13", "GET", format!("{base}/sobjects/{sobj}/describe/layouts"), &format!("{sobj} Page Layouts"), "Describe page layouts"),
        mk("sobject", "sobj-14", "GET", format!("{base}/sobjects/{sobj}/describe/approvalLayouts"), &format!("{sobj} Approval Layouts"), "Describe approval layouts"),
        mk("sobject", "sobj-15", "GET", format!("{base}/sobjects/{sobj}/quickActions"), &format!("{sobj} Quick Actions"), "List object-specific quick actions"),
    ];

    let cat3 = vec![
        mk("query", "q-1", "GET", format!("{base}/query/?q=SELECT+Id,Name+FROM+{sobj}+LIMIT+10"), "SOQL Query", "Execute a SOQL query"),
        mk("query", "q-2", "GET", format!("{base}/queryAll/?q=SELECT+Id,Name+FROM+{sobj}+LIMIT+10"), "SOQL QueryAll (incl. Deleted)", "Query including archived & deleted rows"),
        mk("query", "q-3", "GET", format!("{base}/search/?q=FIND+%7BAcme%7D+IN+ALL+FIELDS"), "SOSL Search", "Full-text SOSL search across objects"),
        mk("query", "q-4", "GET", format!("{base}/parameterizedSearch/?q=Acme&sobject={sobj}"), "Parameterized Search", "Structured search for an SObject"),
    ];

    let cat4 = vec![
        mk("comp", "c-1", "POST", format!("{base}/composite"), "Composite Request", "Execute multiple dependent REST subrequests"),
        mk("comp", "c-2", "POST", format!("{base}/composite/batch"), "Composite Batch", "Execute up to 25 independent subrequests"),
        mk("comp", "c-3", "POST", format!("{base}/composite/tree/{sobj}"), "Composite SObject Tree", "Insert nested parent-child SObject records"),
        mk("comp", "c-4", "POST", format!("{base}/composite/sobjects"), "SObject Collections Create", "Insert up to 200 records in one call"),
        mk("comp", "c-5", "PATCH", format!("{base}/composite/sobjects"), "SObject Collections Update", "Update up to 200 records in one call"),
        mk("comp", "c-6", "DELETE", format!("{base}/composite/sobjects?ids={{ids}}"), "SObject Collections Delete", "Delete up to 200 records in one call"),
    ];

    let cat5 = vec![
        mk("bulk", "b-1", "GET", format!("{base}/jobs/ingest"), "List Bulk Ingest Jobs", "List Bulk API 2.0 ingest jobs"),
        mk("bulk", "b-2", "POST", format!("{base}/jobs/ingest"), "Create Bulk Ingest Job", "Create a new Bulk API 2.0 ingest job"),
        mk("bulk", "b-3", "GET", format!("{base}/jobs/query"), "List Bulk Query Jobs", "List Bulk API 2.0 query jobs"),
        mk("bulk", "b-4", "POST", format!("{base}/jobs/query"), "Create Bulk Query Job", "Start an async Bulk API 2.0 query"),
    ];

    let cat6 = vec![
        mk("tooling", "t-1", "GET", format!("{base}/tooling/query/?q=SELECT+Id,Name+FROM+ApexClass+LIMIT+20"), "Tooling SOQL Query", "Query Tooling API metadata objects"),
        mk("tooling", "t-2", "GET", format!("{base}/tooling/sobjects"), "Tooling SObjects", "List all Tooling API SObjects"),
        mk("tooling", "t-3", "GET", format!("{base}/tooling/executeAnonymous/?anonymousBody=System.debug('Hi');"), "Execute Anonymous Apex", "Run anonymous Apex via Tooling API"),
        mk("tooling", "t-4", "GET", format!("{base}/actions/standard"), "Standard Invocable Actions", "List standard Flow/Apex invocable actions"),
        mk("tooling", "t-5", "GET", format!("{base}/actions/custom"), "Custom Invocable Actions", "List custom @InvocableMethod actions"),
    ];

    let cat7 = vec![
        mk("analytics", "a-1", "GET", format!("{base}/analytics/reports"), "Reports List", "List accessible Salesforce reports"),
        mk("analytics", "a-2", "GET", format!("{base}/analytics/dashboards"), "Dashboards List", "List accessible dashboards"),
        mk("analytics", "a-3", "GET", format!("{base}/chatter/feeds/news/me/feed-elements"), "Chatter News Feed", "Get current user's Chatter feed"),
        mk("analytics", "a-4", "GET", format!("{base}/process/approvals"), "Pending Approvals", "List active approval processes"),
        mk("analytics", "a-5", "POST", format!("{base}/process/approvals"), "Submit Approval Request", "Submit or process an approval"),
    ];

    let cat8: Vec<ApiEndpointItem> = root_resources
        .iter()
        .map(|(key, path)| {
            mk(
                "root",
                &format!("root-{key}"),
                "GET",
                path.clone(),
                key,
                &format!("Live org root resource: {path}"),
            )
        })
        .collect();

    let cat9: Vec<ApiEndpointItem> = all_sobjects
        .iter()
        .map(|s| ApiEndpointItem {
            id: format!("dir-{}", s.name),
            is_custom: false,
            category: "directory".to_string(),
            name: format!("{} — {}", s.name, s.label),
            method: "GET".to_string(),
            path: format!("{base}/sobjects/{}/describe", s.name),
            description: format!("Click to switch Active SObject to {} ({})", s.name, s.label),
            sobject_name: Some(s.name.clone()),
            class_name: None,
            file_path: None,
            line_number: None,
        })
        .collect();

    vec![
        ("1. PLATFORM & ORG LIMITS", cat1),
        ("2. SOBJECT REST APIS", cat2),
        ("3. SOQL, SOSL & SEARCH APIS", cat3),
        ("4. COMPOSITE, BATCH & COLLECTIONS", cat4),
        ("5. BULK API 2.0 (INGEST & QUERY JOBS)", cat5),
        ("6. TOOLING & INVOCABLE ACTIONS", cat6),
        ("7. ANALYTICS, CHATTER & APPROVALS", cat7),
        ("8. LIVE ORG ROOT RESOURCES", cat8),
        ("9. ALL STANDARD SOBJECTS DIRECTORY", cat9),
    ]
}

pub fn generate_sobject_sample_body(org: &str, sobject: &str) -> Result<String, String> {
    let json = sf_api().rest_json(org, "GET", &format!("sobjects/{}/describe", url_encode(sobject)), None)?;
    let mut obj = serde_json::Map::new();
    if let Some(fields) = json.get("fields").and_then(|v| v.as_array()) {
        for f in fields {
            let createable = f.get("createable").and_then(|v| v.as_bool()).unwrap_or(false);
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if !createable || name.is_empty() {
                continue;
            }
            let nillable = f.get("nillable").and_then(|v| v.as_bool()).unwrap_or(true);
            let is_custom = f.get("custom").and_then(|v| v.as_bool()).unwrap_or(false);
            if nillable && !is_custom && name != "Name" && name != "Subject" && name != "LastName" {
                continue;
            }
            let ftype = f.get("type").and_then(|v| v.as_str()).unwrap_or("string");
            let val = match ftype {
                "boolean" => serde_json::Value::Bool(false),
                "int" | "integer" | "long" => serde_json::json!(0),
                "double" | "currency" | "percent" => serde_json::json!(0.0),
                _ => serde_json::Value::String(String::new()),
            };
            obj.insert(name.to_string(), val);
            if obj.len() >= 18 {
                break;
            }
        }
    }
    Ok(serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_else(|_| "{}".to_string()))
}

pub fn discover_platform_events_full(root: &Path, org: &str) -> Vec<PlatformEventInfo> {
    let mut map: HashMap<String, PlatformEventInfo> = HashMap::new();

    for ev in discover_platform_events_in_workspace(root) {
        map.insert(
            ev.clone(),
            PlatformEventInfo {
                channel: format!("/event/{ev}"),
                label: ev.clone(),
                custom: true,
                description: "Local workspace Platform Event".to_string(),
                name: ev,
            },
        );
    }

    if !org.trim().is_empty()
        && let Ok(json) = sf_api().rest_json(org, "GET", "sobjects/", None)
        && let Some(arr) = json.get("sobjects").and_then(|v| v.as_array())
    {
        for s in arr {
            let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let key_prefix = s.get("keyPrefix").and_then(|v| v.as_str()).unwrap_or("");
            let assoc = s.get("associateEntityType").and_then(|v| v.as_str()).unwrap_or("");
            let triggerable = s.get("triggerable").and_then(|v| v.as_bool()).unwrap_or(false);
            let is_pe = name.ends_with("__e")
                || assoc.eq_ignore_ascii_case("PlatformEvent")
                || key_prefix == "e00"
                || (triggerable && name.ends_with("Event"));
            if !is_pe {
                continue;
            }
            let label = s.get("label").and_then(|v| v.as_str()).unwrap_or(name).to_string();
            let custom = name.ends_with("__e") || s.get("custom").and_then(|v| v.as_bool()).unwrap_or(false);
            map.insert(
                name.to_string(),
                PlatformEventInfo {
                    name: name.to_string(),
                    label: label.clone(),
                    custom,
                    channel: format!("/event/{name}"),
                    description: format!("{label} · /event/{name}"),
                },
            );
        }
    }

    let mut list: Vec<PlatformEventInfo> = map.into_values().collect();
    list.sort_by(|a, b| b.custom.cmp(&a.custom).then_with(|| a.name.cmp(&b.name)));
    list
}

pub fn describe_platform_event_full(
    org: &str,
    event_name: &str,
) -> Result<(Vec<PlatformEventFieldInfo>, String, String), String> {
    let json = sf_api().rest_json(org, "GET", &format!("sobjects/{}/describe", url_encode(event_name)), None)?;
    let mut fields = Vec::new();
    let mut json_obj = serde_json::Map::new();
    let mut apex_assigns = Vec::new();

    if let Some(arr) = json.get("fields").and_then(|v| v.as_array()) {
        for f in arr {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let createable = f.get("createable").and_then(|v| v.as_bool()).unwrap_or(false);
            if name.is_empty()
                || !createable
                || matches!(name, "ReplayId" | "CreatedById" | "CreatedDate" | "EventUuid")
            {
                continue;
            }
            let label = f.get("label").and_then(|v| v.as_str()).unwrap_or(name).to_string();
            let ftype = f.get("type").and_then(|v| v.as_str()).unwrap_or("string").to_string();
            let nillable = f.get("nillable").and_then(|v| v.as_bool()).unwrap_or(true);
            fields.push(PlatformEventFieldInfo {
                name: name.to_string(),
                label,
                field_type: ftype,
                required: !nillable,
                nillable,
            });
            json_obj.insert(name.to_string(), serde_json::Value::String(String::new()));
            apex_assigns.push(format!("    {name} = ''"));
        }
    }

    let json_template =
        serde_json::to_string_pretty(&serde_json::Value::Object(json_obj)).unwrap_or_else(|_| "{}".to_string());
    let body_inner = if apex_assigns.is_empty() {
        String::new()
    } else {
        format!("\n{}\n", apex_assigns.join(",\n"))
    };
    let apex_template = format!(
        "{event_name} evt = new {event_name}({body_inner});\nDatabase.SaveResult sr = EventBus.publish(evt);\nSystem.debug('Published {event_name} -> Success: ' + sr.isSuccess() + ' | Id: ' + sr.getId());"
    );
    Ok((fields, json_template, apex_template))
}

pub fn publish_platform_event(
    org: &str,
    event_api_name: &str,
    payload_json: &str,
) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(payload_json).map_err(|e| format!("Invalid JSON payload: {e}"))?;
    let res = sf_api().rest_json(
        org,
        "POST",
        &format!("sobjects/{}/", url_encode(event_api_name)),
        Some(&val),
    )?;
    Ok(serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string()))
}

pub fn soql_result_to_csv(columns: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    out.push_str(&columns.join(","));
    out.push('\n');
    for r in rows {
        let escaped: Vec<String> = r
            .iter()
            .map(|c| {
                if c.contains(',') || c.contains('"') || c.contains('\n') {
                    format!("\"{}\"", c.replace('"', "\"\""))
                } else {
                    c.clone()
                }
            })
            .collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    out
}

pub fn soql_result_to_json(columns: &[String], rows: &[Vec<String>]) -> String {
    let records: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let mut map = serde_json::Map::new();
            for (idx, col) in columns.iter().enumerate() {
                map.insert(
                    col.clone(),
                    serde_json::Value::String(r.get(idx).cloned().unwrap_or_default()),
                );
            }
            serde_json::Value::Object(map)
        })
        .collect();
    serde_json::to_string_pretty(&records).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_soql_table_to_csv_and_json() {
        let cols = vec!["Id".to_string(), "Name".to_string()];
        let rows = vec![vec!["001A".to_string(), "Acme, Inc.".to_string()]];
        let csv = soql_result_to_csv(&cols, &rows);
        assert!(csv.contains("\"Acme, Inc.\""));
        let json = soql_result_to_json(&cols, &rows);
        assert!(json.contains("\"Name\": \"Acme, Inc.\""));
    }
}
