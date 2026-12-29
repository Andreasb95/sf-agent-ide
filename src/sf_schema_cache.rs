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
