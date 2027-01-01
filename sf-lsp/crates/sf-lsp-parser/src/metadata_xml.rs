use quick_xml::de::from_str;
use serde::Deserialize;

use crate::ParserError;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObjectMetadata {
    pub label: Option<String>,
    pub plural_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldMetadata {
    pub full_name: String,
    pub label: Option<String>,
    pub field_type: Option<String>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LwcBundleMeta {
    pub is_exposed: bool,
    pub api_version: Option<String>,
    pub targets: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCustomObject {
    label: Option<String>,
    plural_label: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCustomField {
    full_name: Option<String>,
    label: Option<String>,
    #[serde(rename = "type")]
    field_type: Option<String>,
    required: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLightningComponentBundle {
    is_exposed: Option<bool>,
    api_version: Option<String>,
    targets: Option<RawTargets>,
}

#[derive(Debug, Deserialize)]
struct RawTargets {
    #[serde(rename = "target", default)]
    target: Vec<String>,
}

/// Parses a Salesforce `.object-meta.xml` file.
pub fn parse_object_meta(xml: &str) -> Result<ObjectMetadata, ParserError> {
    let raw: RawCustomObject =
        from_str(xml).map_err(|e| ParserError::Xml(format!("object-meta.xml: {e}")))?;
    Ok(ObjectMetadata {
        label: raw.label,
        plural_label: raw.plural_label,
    })
}

/// Parses a Salesforce `.field-meta.xml` file.
pub fn parse_field_meta(xml: &str) -> Result<FieldMetadata, ParserError> {
    let raw: RawCustomField = from_str(xml).map_err(|e| ParserError::Xml(format!("field-meta.xml: {e}")))?;
    Ok(FieldMetadata {
        full_name: raw.full_name.unwrap_or_default(),
        label: raw.label,
        field_type: raw.field_type,
        required: raw.required.unwrap_or(false),
    })
}

/// Parses an LWC `.js-meta.xml` bundle descriptor.
pub fn parse_lwc_meta(xml: &str) -> Result<LwcBundleMeta, ParserError> {
    let raw: RawLightningComponentBundle =
        from_str(xml).map_err(|e| ParserError::Xml(format!("js-meta.xml: {e}")))?;
    Ok(LwcBundleMeta {
        is_exposed: raw.is_exposed.unwrap_or(false),
        api_version: raw.api_version,
        targets: raw.targets.map(|t| t.target).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_field_meta_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<CustomField xmlns="http://soap.sforce.com/2006/04/metadata">
    <fullName>Customer_Tier__c</fullName>
    <label>Customer Tier</label>
    <type>Picklist</type>
    <required>true</required>
</CustomField>"#;
        let parsed = parse_field_meta(xml).expect("valid field xml");
        assert_eq!(parsed.full_name, "Customer_Tier__c");
        assert_eq!(parsed.label.as_deref(), Some("Customer Tier"));
        assert_eq!(parsed.field_type.as_deref(), Some("Picklist"));
        assert!(parsed.required);
    }

    #[test]
    fn parses_lwc_meta_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<LightningComponentBundle xmlns="http://soap.sforce.com/2006/04/metadata">
    <apiVersion>61.0</apiVersion>
    <isExposed>true</isExposed>
    <targets>
        <target>lightning__RecordPage</target>
        <target>lightning__AppPage</target>
    </targets>
</LightningComponentBundle>"#;
        let parsed = parse_lwc_meta(xml).expect("valid lwc xml");
        assert!(parsed.is_exposed);
        assert_eq!(parsed.api_version.as_deref(), Some("61.0"));
        assert_eq!(
            parsed.targets,
            vec!["lightning__RecordPage", "lightning__AppPage"]
        );
    }
}
