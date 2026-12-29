use crate::sf_schema_cache::OrgSchemaCache;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaDiffKind {
    OnlyInSource,
    OnlyInTarget,
    TypeChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgSchemaDiffRow {
    pub kind: SchemaDiffKind,
    pub sobject: String,
    pub field: Option<String>,
    pub detail: String,
}

pub fn diff_org_schemas(source: &OrgSchemaCache, target: &OrgSchemaCache) -> Vec<OrgSchemaDiffRow> {
    let mut rows = Vec::new();
    for (name, src_obj) in &source.sobjects {
        match target.get_case_insensitive(name) {
            None => rows.push(OrgSchemaDiffRow {
                kind: SchemaDiffKind::OnlyInSource,
                sobject: src_obj.name.clone(),
                field: None,
                detail: format!("{} fields (missing in {})", src_obj.fields.len(), target.org),
            }),
            Some(tgt_obj) => {
                for sf in &src_obj.fields {
                    match tgt_obj
                        .fields
                        .iter()
                        .find(|tf| tf.name.eq_ignore_ascii_case(&sf.name))
                    {
                        None => rows.push(OrgSchemaDiffRow {
                            kind: SchemaDiffKind::OnlyInSource,
                            sobject: src_obj.name.clone(),
                            field: Some(sf.name.clone()),
                            detail: format!("type={} (missing in {})", sf.field_type, target.org),
                        }),
                        Some(tf) if tf.field_type != sf.field_type => rows.push(OrgSchemaDiffRow {
                            kind: SchemaDiffKind::TypeChanged,
                            sobject: src_obj.name.clone(),
                            field: Some(sf.name.clone()),
                            detail: format!("{} -> {}", sf.field_type, tf.field_type),
                        }),
                        _ => {}
                    }
                }
            }
        }
    }
    for (name, tgt_obj) in &target.sobjects {
        if source.get_case_insensitive(name).is_none() {
            rows.push(OrgSchemaDiffRow {
                kind: SchemaDiffKind::OnlyInTarget,
                sobject: tgt_obj.name.clone(),
                field: None,
                detail: format!("{} fields (only in {})", tgt_obj.fields.len(), target.org),
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_bridge::SObjectFieldInfo;

    #[test]
    fn diffs_two_org_schema_caches() {
        let mut src = OrgSchemaCache {
            org: "uat".into(),
            ..Default::default()
        };
        src.upsert_from_field_info(
            "Account",
            &[
                SObjectFieldInfo {
                    name: "Tier__c".into(),
                    label: "Tier".into(),
                    field_type: "picklist".into(),
                    custom: true,
                },
                SObjectFieldInfo {
                    name: "Score__c".into(),
                    label: "Score".into(),
                    field_type: "double".into(),
                    custom: true,
                },
            ],
        );

        let mut tgt = OrgSchemaCache {
            org: "prod".into(),
            ..Default::default()
        };
        tgt.upsert_from_field_info(
            "Account",
            &[SObjectFieldInfo {
                name: "Tier__c".into(),
                label: "Tier".into(),
                field_type: "string".into(),
                custom: true,
            }],
        );

        let diff = diff_org_schemas(&src, &tgt);
        assert!(diff.iter().any(|r| r.kind == SchemaDiffKind::OnlyInSource && r.field.as_deref() == Some("Score__c")));
        assert!(diff.iter().any(|r| r.kind == SchemaDiffKind::TypeChanged && r.field.as_deref() == Some("Tier__c")));
    }
}
