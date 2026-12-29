use crate::sf_perm_builder::PermissionDocument;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticDiffKind {
    Added,
    Removed,
    Modified,
}

impl SemanticDiffKind {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Removed => "-",
            Self::Modified => "~",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticDiffEntry {
    pub kind: SemanticDiffKind,
    pub category: String,
    pub target: String,
    pub detail: String,
}

pub fn is_semantic_metadata_path(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    lower.ends_with(".permissionset-meta.xml")
        || lower.ends_with(".profile-meta.xml")
        || lower.ends_with(".flow-meta.xml")
}

pub fn compute_semantic_diff(
    rel_path: &str,
    old_xml: &str,
    new_xml: &str,
) -> Option<Vec<SemanticDiffEntry>> {
    let lower = rel_path.to_ascii_lowercase();
    if lower.ends_with(".permissionset-meta.xml") || lower.ends_with(".profile-meta.xml") {
        Some(diff_permission_xml(rel_path, old_xml, new_xml))
    } else if lower.ends_with(".flow-meta.xml") {
        Some(diff_flow_xml(old_xml, new_xml))
    } else {
        None
    }
}

pub fn diff_permission_xml(
    rel_path: &str,
    old_xml: &str,
    new_xml: &str,
) -> Vec<SemanticDiffEntry> {
    let old_doc = PermissionDocument::parse_xml(rel_path, old_xml);
    let new_doc = PermissionDocument::parse_xml(rel_path, new_xml);
    let mut out = Vec::new();

    // Object permissions
    let old_objs: BTreeMap<&str, _> = old_doc
        .object_perms
        .iter()
        .map(|o| (o.object.as_str(), o))
        .collect();
    let new_objs: BTreeMap<&str, _> = new_doc
        .object_perms
        .iter()
        .map(|o| (o.object.as_str(), o))
        .collect();
    for (name, n) in &new_objs {
        let perms = format!(
            "R:{} C:{} E:{} D:{} VA:{} MA:{}",
            n.allow_read,
            n.allow_create,
            n.allow_edit,
            n.allow_delete,
            n.view_all_records,
            n.modify_all_records
        );
        match old_objs.get(name) {
            None => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Added,
                category: "Object".to_string(),
                target: (*name).to_string(),
                detail: perms,
            }),
            Some(o)
                if (
                    o.allow_read,
                    o.allow_create,
                    o.allow_edit,
                    o.allow_delete,
                    o.view_all_records,
                    o.modify_all_records,
                ) != (
                    n.allow_read,
                    n.allow_create,
                    n.allow_edit,
                    n.allow_delete,
                    n.view_all_records,
                    n.modify_all_records,
                ) =>
            {
                out.push(SemanticDiffEntry {
                    kind: SemanticDiffKind::Modified,
                    category: "Object".to_string(),
                    target: (*name).to_string(),
                    detail: perms,
                });
            }
            _ => {}
        }
    }
    for name in old_objs.keys() {
        if !new_objs.contains_key(name) {
            out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Removed,
                category: "Object".to_string(),
                target: (*name).to_string(),
                detail: "Removed object permission".to_string(),
            });
        }
    }

    // Field permissions
    let old_fields: BTreeMap<&str, (bool, bool)> = old_doc
        .field_perms
        .iter()
        .map(|f| (f.field.as_str(), (f.readable, f.editable)))
        .collect();
    let new_fields: BTreeMap<&str, (bool, bool)> = new_doc
        .field_perms
        .iter()
        .map(|f| (f.field.as_str(), (f.readable, f.editable)))
        .collect();
    for (field, &(r, e)) in &new_fields {
        match old_fields.get(field) {
            None => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Added,
                category: "Field".to_string(),
                target: (*field).to_string(),
                detail: format!("Read:{r}, Edit:{e}"),
            }),
            Some(&prev) if prev != (r, e) => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Modified,
                category: "Field".to_string(),
                target: (*field).to_string(),
                detail: format!("Read:{r}, Edit:{e}"),
            }),
            _ => {}
        }
    }
    for field in old_fields.keys() {
        if !new_fields.contains_key(field) {
            out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Removed,
                category: "Field".to_string(),
                target: (*field).to_string(),
                detail: "Removed field permission".to_string(),
            });
        }
    }

    // Apex class accesses
    let old_cls: BTreeMap<&str, bool> = old_doc
        .class_accesses
        .iter()
        .map(|c| (c.name.as_str(), c.enabled))
        .collect();
    let new_cls: BTreeMap<&str, bool> = new_doc
        .class_accesses
        .iter()
        .map(|c| (c.name.as_str(), c.enabled))
        .collect();
    for (cls, &en) in &new_cls {
        match old_cls.get(cls) {
            None => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Added,
                category: "ApexClass".to_string(),
                target: (*cls).to_string(),
                detail: format!("enabled={en}"),
            }),
            Some(&prev) if prev != en => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Modified,
                category: "ApexClass".to_string(),
                target: (*cls).to_string(),
                detail: format!("enabled={en}"),
            }),
            _ => {}
        }
    }
    for cls in old_cls.keys() {
        if !new_cls.contains_key(cls) {
            out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Removed,
                category: "ApexClass".to_string(),
                target: (*cls).to_string(),
                detail: "Removed Apex class access".to_string(),
            });
        }
    }

    out
}

fn extract_flow_blocks(xml: &str) -> BTreeMap<(String, String), String> {
    let tags = [
        ("decisions", "Decision"),
        ("assignments", "Assignment"),
        ("recordLookups", "Get Records"),
        ("recordCreates", "Create Records"),
        ("recordUpdates", "Update Records"),
        ("recordDeletes", "Delete Records"),
        ("actionCalls", "Action"),
        ("loops", "Loop"),
        ("screens", "Screen"),
        ("variables", "Variable"),
    ];
    let mut map = BTreeMap::new();
    for (tag, label) in tags {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut cursor = 0usize;
        while let Some(start_rel) = xml[cursor..].find(&open) {
            let start = cursor + start_rel;
            let body_start = start + open.len();
            let Some(end_rel) = xml[body_start..].find(&close) else {
                break;
            };
            let body = xml[body_start..body_start + end_rel].trim();
            let name = extract_xml_tag_value(body, "name").unwrap_or_else(|| "unnamed".to_string());
            map.insert((label.to_string(), name), body.to_string());
            cursor = body_start + end_rel + close.len();
        }
    }
    map
}

fn extract_xml_tag_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    Some(xml[s..e].trim().to_string())
}

pub fn diff_flow_xml(old_xml: &str, new_xml: &str) -> Vec<SemanticDiffEntry> {
    let old_blocks = extract_flow_blocks(old_xml);
    let new_blocks = extract_flow_blocks(new_xml);
    let mut out = Vec::new();

    for ((cat, name), new_body) in &new_blocks {
        match old_blocks.get(&(cat.clone(), name.clone())) {
            None => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Added,
                category: cat.clone(),
                target: name.clone(),
                detail: format!("Added {cat}"),
            }),
            Some(old_body) if old_body != new_body => out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Modified,
                category: cat.clone(),
                target: name.clone(),
                detail: format!("Modified {cat}"),
            }),
            _ => {}
        }
    }
    for (cat, name) in old_blocks.keys() {
        if !new_blocks.contains_key(&(cat.clone(), name.clone())) {
            out.push(SemanticDiffEntry {
                kind: SemanticDiffKind::Removed,
                category: cat.clone(),
                target: name.clone(),
                detail: format!("Removed {cat}"),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffs_permission_set_xml_semantically() {
        let old_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PermissionSet xmlns="http://soap.sforce.com/2006/04/metadata">
  <fieldPermissions>
    <field>Account.Industry</field>
    <readable>true</readable>
    <editable>false</editable>
  </fieldPermissions>
</PermissionSet>"#;
        let new_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PermissionSet xmlns="http://soap.sforce.com/2006/04/metadata">
  <fieldPermissions>
    <field>Account.Industry</field>
    <readable>true</readable>
    <editable>true</editable>
  </fieldPermissions>
  <classAccesses>
    <apexClass>LeadScoringService</apexClass>
    <enabled>true</enabled>
  </classAccesses>
</PermissionSet>"#;

        let diff = compute_semantic_diff("force-app/main/default/permissionsets/Sales.permissionset-meta.xml", old_xml, new_xml)
            .unwrap();
        assert!(diff.iter().any(|d| d.kind == SemanticDiffKind::Modified && d.target == "Account.Industry"));
        assert!(diff.iter().any(|d| d.kind == SemanticDiffKind::Added && d.target == "LeadScoringService"));
    }

    #[test]
    fn diffs_flow_xml_semantically() {
        let old_xml = "<Flow><decisions><name>Check_Amount</name><rules><name>High</name></rules></decisions></Flow>";
        let new_xml = "<Flow><decisions><name>Check_Amount</name><rules><name>VeryHigh</name></rules></decisions><assignments><name>Set_Tier</name></assignments></Flow>";
        let diff = compute_semantic_diff("force-app/main/default/flows/Lead_Route.flow-meta.xml", old_xml, new_xml).unwrap();
        assert!(diff.iter().any(|d| d.kind == SemanticDiffKind::Modified && d.category == "Decision" && d.target == "Check_Amount"));
        assert!(diff.iter().any(|d| d.kind == SemanticDiffKind::Added && d.category == "Assignment" && d.target == "Set_Tier"));
    }
}
