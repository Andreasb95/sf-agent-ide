use crate::sf_api::sf_api;
use crate::sf_schema_cache::CachedSObjectSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkOperation {
    Insert,
    Update,
    Upsert,
    Delete,
}

impl BulkOperation {
    pub fn api_str(self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Upsert => "upsert",
            Self::Delete => "delete",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BulkFieldMapping {
    pub csv_header: String,
    pub sobject_field: Option<String>,
}

pub fn parse_csv_headers_and_preview(csv_text: &str, max_rows: usize) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return (Vec::new(), Vec::new());
    };
    let headers: Vec<String> = header_line
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect();
    let rows = lines
        .take(max_rows)
        .map(|l| {
            l.split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect()
        })
        .collect();
    (headers, rows)
}

pub fn auto_map_csv_headers(
    headers: &[String],
    schema: Option<&CachedSObjectSchema>,
) -> Vec<BulkFieldMapping> {
    headers
        .iter()
        .map(|h| {
            let matched = schema.and_then(|s| {
                s.fields
                    .iter()
                    .find(|f| {
                        f.name.eq_ignore_ascii_case(h) || f.label.eq_ignore_ascii_case(h)
                    })
                    .map(|f| f.name.clone())
            });
            BulkFieldMapping {
                csv_header: h.clone(),
                sobject_field: matched,
            }
        })
        .collect()
}

pub fn create_bulk_ingest_job(
    org: &str,
    sobject: &str,
    op: BulkOperation,
    external_id_field: Option<&str>,
) -> Result<String, String> {
    let mut body = serde_json::json!({
        "object": sobject,
        "operation": op.api_str(),
        "contentType": "CSV",
        "lineEnding": "LF"
    });
    if op == BulkOperation::Upsert
        && let Some(ext) = external_id_field
        && !ext.trim().is_empty()
    {
        body["externalIdFieldName"] = serde_json::Value::String(ext.trim().to_string());
    }
    let resp = sf_api().rest_json(org, "POST", "jobs/ingest", Some(&body))?;
    resp.get("id")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .ok_or_else(|| "Bulk API 2.0 job response missing id".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sf_schema_cache::{CachedSObjectField, CachedSObjectSchema};

    #[test]
    fn parses_csv_and_automaps_to_cached_schema() {
        let csv = "Name,Customer Tier,UnknownCol\nAcme,Gold,foo\n";
        let (headers, rows) = parse_csv_headers_and_preview(csv, 10);
        assert_eq!(headers, vec!["Name", "Customer Tier", "UnknownCol"]);
        assert_eq!(rows.len(), 1);

        let schema = CachedSObjectSchema {
            name: "Account".into(),
            label: "Account".into(),
            fields: vec![
                CachedSObjectField {
                    name: "Name".into(),
                    label: "Account Name".into(),
                    field_type: "string".into(),
                    custom: false,
                    reference_to: vec![],
                    nillable: false,
                    updateable: true,
                },
                CachedSObjectField {
                    name: "Tier__c".into(),
                    label: "Customer Tier".into(),
                    field_type: "picklist".into(),
                    custom: true,
                    reference_to: vec![],
                    nillable: true,
                    updateable: true,
                },
            ],
            child_relationships: vec![],
            fetched_at_epoch_secs: 0,
        };
        let mapped = auto_map_csv_headers(&headers, Some(&schema));
        assert_eq!(mapped[0].sobject_field.as_deref(), Some("Name"));
        assert_eq!(mapped[1].sobject_field.as_deref(), Some("Tier__c"));
        assert_eq!(mapped[2].sobject_field, None);
    }
}
