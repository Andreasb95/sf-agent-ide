use crate::harness_bridge::SObjectFieldInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedSObjectField {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub custom: bool,
    #[serde(default)]
    pub reference_to: Vec<String>,
    #[serde(default)]
    pub nillable: bool,
    #[serde(default)]
    pub updateable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedSObjectSchema {
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub fields: Vec<CachedSObjectField>,
    #[serde(default)]
    pub child_relationships: Vec<String>,
    #[serde(default)]
    pub fetched_at_epoch_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OrgSchemaCache {
    pub org: String,
    pub sobjects: BTreeMap<String, CachedSObjectSchema>,
    #[serde(skip)]
    pub revision: u64,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn sanitize_org_filename(org: &str) -> String {
    let sanitized: String = org
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "default_org".to_string()
    } else {
        sanitized
    }
}

pub fn default_schema_cache_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("schema_cache"))
}

impl OrgSchemaCache {
    pub fn load_for_org(org: &str) -> Self {
        let Some(dir) = default_schema_cache_dir() else {
            return Self {
                org: org.to_string(),
                ..Default::default()
            };
        };
        Self::load_from_dir(&dir, org)
    }

    pub fn load_from_dir(dir: &Path, org: &str) -> Self {
        let trimmed = org.trim();
        if trimmed.is_empty() || trimmed == "No Org" {
            return Self::default();
        }
        let path = dir.join(format!("{}.json", sanitize_org_filename(trimmed)));
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(mut parsed) = serde_json::from_str::<Self>(&raw)
        {
            if parsed.org.is_empty() {
                parsed.org = trimmed.to_string();
            }
            parsed.revision = 1;
            return parsed;
        }
        Self {
            org: trimmed.to_string(),
            sobjects: BTreeMap::new(),
            revision: 0,
        }
    }

    pub fn save_default(&self) -> Result<(), String> {
        let Some(dir) = default_schema_cache_dir() else {
            return Ok(());
        };
        self.save_to_dir(&dir)
    }

    pub fn save_to_dir(&self, dir: &Path) -> Result<(), String> {
        let trimmed = self.org.trim();
        if trimmed.is_empty() || trimmed == "No Org" {
            return Ok(());
        }
        fs::create_dir_all(dir).map_err(|e| format!("create schema cache dir: {e}"))?;
        let path = dir.join(format!("{}.json", sanitize_org_filename(trimmed)));
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize schema cache: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("write schema cache: {e}"))
    }

    pub fn upsert_from_field_info(&mut self, sobject: &str, fields: &[SObjectFieldInfo]) {
        let key = sobject.trim().to_string();
        if key.is_empty() {
            return;
        }
        let cached_fields: Vec<CachedSObjectField> = fields
            .iter()
            .map(|f| CachedSObjectField {
                name: f.name.clone(),
                label: f.label.clone(),
                field_type: f.field_type.clone(),
                custom: f.custom,
                reference_to: Vec::new(),
                nillable: true,
                updateable: true,
            })
            .collect();
        self.sobjects.insert(
            key.clone(),
            CachedSObjectSchema {
                name: key,
                label: String::new(),
                fields: cached_fields,
                child_relationships: Vec::new(),
                fetched_at_epoch_secs: now_epoch_secs(),
            },
        );
        self.revision = self.revision.saturating_add(1);
    }

    #[allow(dead_code)]
    pub fn upsert_from_describe_json(&mut self, sobject: &str, json: &serde_json::Value) {
        let root = json.get("result").unwrap_or(json);
        let name = root
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(sobject)
            .to_string();
        if name.trim().is_empty() {
            return;
        }
        let label = root
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let fields = root
            .get("fields")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|f| CachedSObjectField {
                        name: f
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        label: f
                            .get("label")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        field_type: f
                            .get("type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        custom: f.get("custom").and_then(|v| v.as_bool()).unwrap_or(false),
                        reference_to: f
                            .get("referenceTo")
                            .and_then(|v| v.as_array())
                            .map(|refs| {
                                refs.iter()
                                    .filter_map(|r| r.as_str().map(ToString::to_string))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        nillable: f.get("nillable").and_then(|v| v.as_bool()).unwrap_or(true),
                        updateable: f
                            .get("updateable")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true),
                    })
                    .filter(|f| !f.name.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let child_relationships = root
            .get("childRelationships")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| {
                        let rel = c.get("relationshipName").and_then(|v| v.as_str())?;
                        let child = c.get("childSObject").and_then(|v| v.as_str()).unwrap_or("");
                        if rel.is_empty() {
                            None
                        } else if child.is_empty() {
                            Some(rel.to_string())
                        } else {
                            Some(format!("{rel}->{child}"))
                        }
                    })
                    .take(25)
                    .collect()
            })
            .unwrap_or_default();

        self.sobjects.insert(
            name.clone(),
            CachedSObjectSchema {
                name,
                label,
                fields,
                child_relationships,
                fetched_at_epoch_secs: now_epoch_secs(),
            },
        );
        self.revision = self.revision.saturating_add(1);
    }

    pub fn get_case_insensitive(&self, sobject: &str) -> Option<&CachedSObjectSchema> {
        if let Some(exact) = self.sobjects.get(sobject) {
            return Some(exact);
        }
        let target = sobject.trim().to_ascii_lowercase();
        self.sobjects
            .values()
            .find(|s| s.name.to_ascii_lowercase() == target)
    }

    pub fn cached_sobject_names(&self) -> Vec<String> {
        self.sobjects.keys().cloned().collect()
    }

    pub fn suggest_sobjects(&self, query: &str, limit: usize) -> Vec<&CachedSObjectSchema> {
        let q = query.trim().to_ascii_lowercase();
        self.sobjects
            .values()
            .filter(|s| {
                q.is_empty()
                    || s.name.to_ascii_lowercase().contains(&q)
                    || s.label.to_ascii_lowercase().contains(&q)
            })
            .take(limit)
            .collect()
    }

    pub fn suggest_fields(&self, query: &str, limit: usize) -> Vec<(&str, &CachedSObjectField)> {
        let q = query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for s in self.sobjects.values() {
            for f in &s.fields {
                let full = format!("{}.{}", s.name, f.name);
                if q.is_empty()
                    || full.to_ascii_lowercase().contains(&q)
                    || f.label.to_ascii_lowercase().contains(&q)
                {
                    out.push((s.name.as_str(), f));
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Formats a deterministic, token-efficient schema contract for AI prompts.
    pub fn format_compact_contract(&self, sobject: &str, max_fields: usize) -> Option<String> {
        let schema = self.get_case_insensitive(sobject)?;
        let mut buf = String::new();
        if schema.label.is_empty() {
            buf.push_str(&format!(
                "### SObject `{}` ({} fields)\n",
                schema.name,
                schema.fields.len()
            ));
        } else {
            buf.push_str(&format!(
                "### SObject `{}` — {} ({} fields)\n",
                schema.name,
                schema.label,
                schema.fields.len()
            ));
        }

        // Prioritize custom fields + key standard fields (Id, Name, OwnerId, RecordTypeId) first.
        let mut ordered: Vec<&CachedSObjectField> = schema.fields.iter().collect();
        ordered.sort_by_key(|f| {
            let is_core = matches!(
                f.name.as_str(),
                "Id" | "Name" | "DeveloperName" | "OwnerId" | "RecordTypeId" | "Status" | "StageName"
            );
            (!is_core, !f.custom, f.name.as_str())
        });

        for f in ordered.into_iter().take(max_fields) {
            let mut meta = f.field_type.clone();
            if !f.reference_to.is_empty() {
                meta.push_str("->");
                meta.push_str(&f.reference_to.join("|"));
            }
            if !f.nillable {
                meta.push_str(",req");
            }
            if f.custom {
                meta.push_str(",custom");
            }
            buf.push_str(&format!("- `{}` ({meta})\n", f.name));
        }

        if schema.fields.len() > max_fields {
            buf.push_str(&format!(
                "- ... +{} more fields omitted\n",
                schema.fields.len() - max_fields
            ));
        }
        if !schema.child_relationships.is_empty() {
            buf.push_str(&format!(
                "Child relationships: {}\n",
                schema.child_relationships.join(", ")
            ));
        }
        buf.push('\n');
        Some(buf)
    }

    pub fn format_field_contract(&self, spec: &str) -> Option<String> {
        let (obj, field) = spec.split_once('.')?;
        let schema = self.get_case_insensitive(obj)?;
        let f_target = field.trim().to_ascii_lowercase();
        let f = schema
            .fields
            .iter()
            .find(|f| f.name.to_ascii_lowercase() == f_target)?;
        let refs = if f.reference_to.is_empty() {
            String::new()
        } else {
            format!(" -> {}", f.reference_to.join(", "))
        };
        Some(format!(
            "- `{}.{}`: label=\"{}\", type=`{}{refs}`, custom={}, nillable={}, updateable={}\n",
            schema.name, f.name, f.label, f.field_type, f.custom, f.nillable, f.updateable
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoqlSuggestionKind {
    SObject,
    Field,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoqlSuggestion {
    pub insert_text: String,
    pub detail: String,
    pub kind: SoqlSuggestionKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoqlSuggestionResult {
    pub target_sobject: Option<String>,
    pub partial: String,
    pub missing_cache_for_sobject: bool,
    pub items: Vec<SoqlSuggestion>,
}

const COMMON_STANDARD_SOBJECTS: &[&str] = &[
    "Account",
    "Contact",
    "Opportunity",
    "Case",
    "Lead",
    "Task",
    "Event",
    "User",
    "Campaign",
    "Contract",
    "Order",
    "Product2",
];

/// Extract SOQL SObject or field suggestions for the current text (evaluated at the end of `text`).
pub fn suggest_soql_at_end(text: &str, cache: &OrgSchemaCache) -> SoqlSuggestionResult {
    let trimmed_end = text.trim_end_matches(|c: char| c == ';' || c == ' ');
    let upper = text.to_ascii_uppercase();
    if !upper.contains("SELECT") && !upper.contains("FROM") {
        return SoqlSuggestionResult::default();
    }

    // Extract partial identifier at the end of `text`
    let partial_start = text
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .map(|i| i + 1)
        .unwrap_or(0);
    let partial = text[partial_start..].to_string();
    let before_partial = text[..partial_start].trim_end();
    let prev_word = before_partial
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .rfind(|w| !w.is_empty())
        .unwrap_or("")
        .to_ascii_uppercase();

    // Detect `FROM <SObject>` in the query
    let target_sobject = extract_from_sobject(trimmed_end);

    if prev_word == "FROM" {
        let mut items: Vec<SoqlSuggestion> = cache
            .suggest_sobjects(&partial, 12)
            .into_iter()
            .map(|s| SoqlSuggestion {
                insert_text: s.name.clone(),
                detail: format!("{} fields", s.fields.len()),
                kind: SoqlSuggestionKind::SObject,
            })
            .collect();
        if items.is_empty() {
            let p_low = partial.to_ascii_lowercase();
            items = COMMON_STANDARD_SOBJECTS
                .iter()
                .filter(|name| p_low.is_empty() || name.to_ascii_lowercase().contains(&p_low))
                .take(12)
                .map(|name| SoqlSuggestion {
                    insert_text: (*name).to_string(),
                    detail: "SObject".to_string(),
                    kind: SoqlSuggestionKind::SObject,
                })
                .collect();
        }
        return SoqlSuggestionResult {
            target_sobject,
            partial,
            missing_cache_for_sobject: false,
            items,
        };
    }

    if let Some(ref obj) = target_sobject {
        if let Some(schema) = cache.get_case_insensitive(obj) {
            let p_low = partial.to_ascii_lowercase();
            let mut items: Vec<SoqlSuggestion> = schema
                .fields
                .iter()
                .filter(|f| {
                    p_low.is_empty()
                        || f.name.to_ascii_lowercase().contains(&p_low)
                        || f.label.to_ascii_lowercase().contains(&p_low)
                })
                .take(14)
                .map(|f| SoqlSuggestion {
                    insert_text: f.name.clone(),
                    detail: f.field_type.clone(),
                    kind: SoqlSuggestionKind::Field,
                })
                .collect();
            // Sort prefix matches first
            if !p_low.is_empty() {
                items.sort_by_key(|it| !it.insert_text.to_ascii_lowercase().starts_with(&p_low));
            }
            return SoqlSuggestionResult {
                target_sobject: Some(schema.name.clone()),
                partial,
                missing_cache_for_sobject: false,
                items,
            };
        }
        return SoqlSuggestionResult {
            target_sobject: Some(obj.clone()),
            partial,
            missing_cache_for_sobject: true,
            items: Vec::new(),
        };
    }

    let items = cache
        .suggest_fields(&partial, 12)
        .into_iter()
        .map(|(obj, f)| SoqlSuggestion {
            insert_text: f.name.clone(),
            detail: format!("{obj} · {}", f.field_type),
            kind: SoqlSuggestionKind::Field,
        })
        .collect();
    SoqlSuggestionResult {
        target_sobject: None,
        partial,
        missing_cache_for_sobject: false,
        items,
    }
}

/// Replace the trailing partial token in `text` with `insert_text`.
pub fn apply_soql_suggestion(text: &str, insert_text: &str) -> String {
    let partial_start = text
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .map(|i| i + 1)
        .unwrap_or(0);
    format!("{}{}", &text[..partial_start], insert_text)
}

fn extract_from_sobject(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | ';' | '\''))
        .filter(|t| !t.is_empty())
        .collect();
    for pair in tokens.windows(2) {
        if pair[0].eq_ignore_ascii_case("FROM") {
            let candidate = pair[1];
            if candidate
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !candidate.eq_ignore_ascii_case("WHERE")
                && !candidate.eq_ignore_ascii_case("LIMIT")
            {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upserts_from_describe_json_and_formats_compact_contract() {
        let mut cache = OrgSchemaCache {
            org: "dev-sandbox".to_string(),
            ..Default::default()
        };
        let payload = serde_json::json!({
            "result": {
                "name": "Account",
                "label": "Account",
                "fields": [
                    { "name": "Id", "label": "Account ID", "type": "id", "custom": false, "nillable": false, "updateable": false },
                    { "name": "OwnerId", "label": "Owner ID", "type": "reference", "custom": false, "referenceTo": ["User", "Group"], "nillable": false, "updateable": true },
                    { "name": "Tier__c", "label": "Customer Tier", "type": "picklist", "custom": true, "nillable": true, "updateable": true }
                ],
                "childRelationships": [
                    { "relationshipName": "Contacts", "childSObject": "Contact" }
                ]
            }
        });
        cache.upsert_from_describe_json("Account", &payload);
        assert_eq!(cache.revision, 1);

        let contract = cache.format_compact_contract("account", 20).unwrap();
        assert!(contract.contains("SObject `Account`"));
        assert!(contract.contains("`Tier__c` (picklist,custom)"));
        assert!(contract.contains("`OwnerId` (reference->User|Group,req)"));
        assert!(contract.contains("Contacts->Contact"));

        let field_contract = cache.format_field_contract("Account.Tier__c").unwrap();
        assert!(field_contract.contains("`Account.Tier__c`"));

        let res = suggest_soql_at_end("SELECT Id, Tier FROM Account WHERE ", &cache);
        assert_eq!(res.target_sobject.as_deref(), Some("Account"));
        assert!(!res.missing_cache_for_sobject);
        assert!(res.items.iter().any(|i| i.insert_text == "Tier__c"));

        let completed = apply_soql_suggestion("SELECT Id, Ti", "Tier__c");
        assert_eq!(completed, "SELECT Id, Tier__c");
        assert!(field_contract.contains("custom=true"));
    }

    #[test]
    fn persists_and_reloads_org_schema_cache() {
        let temp = std::env::temp_dir().join("sf_agent_ide_schema_cache_test");
        let _ = fs::remove_dir_all(&temp);

        let mut cache = OrgSchemaCache {
            org: "my@org.sandbox".to_string(),
            ..Default::default()
        };
        cache.upsert_from_field_info(
            "Contact",
            &[SObjectFieldInfo {
                name: "Email".to_string(),
                label: "Email".to_string(),
                field_type: "email".to_string(),
                custom: false,
            }],
        );
        cache.save_to_dir(&temp).unwrap();

        let loaded = OrgSchemaCache::load_from_dir(&temp, "my@org.sandbox");
        assert_eq!(loaded.org, "my@org.sandbox");
        assert_eq!(loaded.sobjects.get("Contact").unwrap().fields.len(), 1);
        assert_eq!(loaded.sobjects.get("Contact").unwrap().fields[0].name, "Email");

        let _ = fs::remove_dir_all(&temp);
    }
}
