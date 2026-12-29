use crate::sf_api::{sf_api, url_encode};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermCategory {
    Overview,
    ObjectsAndFields,
    ApexClasses,
    Flows,
    CustomPermissions,
    Tabs,
    Applications,
    RecordTypes,
    VisualforcePages,
    CustomMetadataSettings,
    UserPermissions,
}

impl PermCategory {
    pub const ALL: &'static [Self] = &[
        Self::Overview,
        Self::ObjectsAndFields,
        Self::ApexClasses,
        Self::Flows,
        Self::CustomPermissions,
        Self::Tabs,
        Self::Applications,
        Self::RecordTypes,
        Self::VisualforcePages,
        Self::CustomMetadataSettings,
        Self::UserPermissions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "1. Overview",
            Self::ObjectsAndFields => "2. Objects & Fields",
            Self::ApexClasses => "3. Apex Classes",
            Self::Flows => "4. Flows",
            Self::CustomPermissions => "5. Custom Permissions",
            Self::Tabs => "6. Tabs",
            Self::Applications => "7. Applications",
            Self::RecordTypes => "8. Record Types",
            Self::VisualforcePages => "9. Visualforce Pages",
            Self::CustomMetadataSettings => "10. Custom Metadata / Settings",
            Self::UserPermissions => "11. User Permissions",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ObjectPermEntry {
    pub object: String,
    pub allow_create: bool,
    pub allow_read: bool,
    pub allow_edit: bool,
    pub allow_delete: bool,
    pub view_all_records: bool,
    pub modify_all_records: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FieldPermEntry {
    pub field: String,
    pub readable: bool,
    pub editable: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NamedToggleEntry {
    pub name: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TabPermEntry {
    pub tab: String,
    pub visibility: String, // Available | Visible | None | DefaultOn | DefaultOff
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppPermEntry {
    pub application: String,
    pub visible: bool,
    pub default_app: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecordTypePermEntry {
    pub record_type: String,
    pub visible: bool,
    pub default_rt: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct PermissionDocument {
    pub rel_path: String,
    pub is_profile: bool,
    pub label: String,
    pub description: String,
    pub has_activation_required: bool,
    pub object_perms: Vec<ObjectPermEntry>,
    pub field_perms: Vec<FieldPermEntry>,
    pub class_accesses: Vec<NamedToggleEntry>,
    pub flow_accesses: Vec<NamedToggleEntry>,
    pub custom_permissions: Vec<NamedToggleEntry>,
    pub tab_settings: Vec<TabPermEntry>,
    pub application_visibilities: Vec<AppPermEntry>,
    pub record_type_visibilities: Vec<RecordTypePermEntry>,
    pub page_accesses: Vec<NamedToggleEntry>,
    pub custom_metadata_accesses: Vec<NamedToggleEntry>,
    pub custom_setting_accesses: Vec<NamedToggleEntry>,
    pub user_permissions: Vec<NamedToggleEntry>,
    pub original_xml: String,
}

impl PermissionDocument {
    pub fn parse_xml(rel_path: &str, xml: &str) -> Self {
        let is_profile = rel_path.to_ascii_lowercase().ends_with(".profile-meta.xml");
        let mut doc = Self {
            rel_path: rel_path.to_string(),
            is_profile,
            label: extract_tag(xml, "label").unwrap_or_default(),
            description: extract_tag(xml, "description").unwrap_or_default(),
            has_activation_required: extract_bool(xml, "hasActivationRequired"),
            original_xml: xml.to_string(),
            ..Default::default()
        };

        for block in extract_blocks(xml, "objectPermissions") {
            doc.object_perms.push(ObjectPermEntry {
                object: extract_tag(&block, "object").unwrap_or_default(),
                allow_create: extract_bool(&block, "allowCreate"),
                allow_read: extract_bool(&block, "allowRead"),
                allow_edit: extract_bool(&block, "allowEdit"),
                allow_delete: extract_bool(&block, "allowDelete"),
                view_all_records: extract_bool(&block, "viewAllRecords"),
                modify_all_records: extract_bool(&block, "modifyAllRecords"),
            });
        }
        for block in extract_blocks(xml, "fieldPermissions") {
            doc.field_perms.push(FieldPermEntry {
                field: extract_tag(&block, "field").unwrap_or_default(),
                readable: extract_bool(&block, "readable"),
                editable: extract_bool(&block, "editable"),
            });
        }
        for block in extract_blocks(xml, "classAccesses") {
            doc.class_accesses.push(NamedToggleEntry {
                name: extract_tag(&block, "apexClass").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "flowAccesses") {
            doc.flow_accesses.push(NamedToggleEntry {
                name: extract_tag(&block, "flow").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "customPermissions") {
            doc.custom_permissions.push(NamedToggleEntry {
                name: extract_tag(&block, "name").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "tabSettings") {
            doc.tab_settings.push(TabPermEntry {
                tab: extract_tag(&block, "tab").unwrap_or_default(),
                visibility: extract_tag(&block, "visibility").unwrap_or_else(|| "Available".to_string()),
            });
        }
        for block in extract_blocks(xml, "applicationVisibilities") {
            doc.application_visibilities.push(AppPermEntry {
                application: extract_tag(&block, "application").unwrap_or_default(),
                visible: extract_bool(&block, "visible"),
                default_app: extract_bool(&block, "default"),
            });
        }
        for block in extract_blocks(xml, "recordTypeVisibilities") {
            doc.record_type_visibilities.push(RecordTypePermEntry {
                record_type: extract_tag(&block, "recordType").unwrap_or_default(),
                visible: extract_bool(&block, "visible"),
                default_rt: extract_bool(&block, "default"),
            });
        }
        for block in extract_blocks(xml, "pageAccesses") {
            doc.page_accesses.push(NamedToggleEntry {
                name: extract_tag(&block, "apexPage").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "customMetadataTypeAccesses") {
            doc.custom_metadata_accesses.push(NamedToggleEntry {
                name: extract_tag(&block, "name").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "customSettingAccesses") {
            doc.custom_setting_accesses.push(NamedToggleEntry {
                name: extract_tag(&block, "name").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        for block in extract_blocks(xml, "userPermissions") {
            doc.user_permissions.push(NamedToggleEntry {
                name: extract_tag(&block, "name").unwrap_or_default(),
                enabled: extract_bool(&block, "enabled"),
            });
        }
        doc
    }

    pub fn to_xml(&self) -> String {
        let root_tag = if self.is_profile { "Profile" } else { "PermissionSet" };
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str(&format!("<{root_tag} xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n"));
        for a in &self.application_visibilities {
            out.push_str(&format!(
                "    <applicationVisibilities>\n        <application>{}</application>\n        <default>{}</default>\n        <visible>{}</visible>\n    </applicationVisibilities>\n",
                xml_esc(&a.application), a.default_app, a.visible
            ));
        }
        for c in &self.class_accesses {
            out.push_str(&format!(
                "    <classAccesses>\n        <apexClass>{}</apexClass>\n        <enabled>{}</enabled>\n    </classAccesses>\n",
                xml_esc(&c.name), c.enabled
            ));
        }
        for cm in &self.custom_metadata_accesses {
            out.push_str(&format!(
                "    <customMetadataTypeAccesses>\n        <enabled>{}</enabled>\n        <name>{}</name>\n    </customMetadataTypeAccesses>\n",
                cm.enabled, xml_esc(&cm.name)
            ));
        }
        for cp in &self.custom_permissions {
            out.push_str(&format!(
                "    <customPermissions>\n        <enabled>{}</enabled>\n        <name>{}</name>\n    </customPermissions>\n",
                cp.enabled, xml_esc(&cp.name)
            ));
        }
        for cs in &self.custom_setting_accesses {
            out.push_str(&format!(
                "    <customSettingAccesses>\n        <enabled>{}</enabled>\n        <name>{}</name>\n    </customSettingAccesses>\n",
                cs.enabled, xml_esc(&cs.name)
            ));
        }
        if !self.description.is_empty() {
            out.push_str(&format!("    <description>{}</description>\n", xml_esc(&self.description)));
        }
        for f in &self.field_perms {
            out.push_str(&format!(
                "    <fieldPermissions>\n        <editable>{}</editable>\n        <field>{}</field>\n        <readable>{}</readable>\n    </fieldPermissions>\n",
                f.editable, xml_esc(&f.field), f.readable
            ));
        }
        for fl in &self.flow_accesses {
            out.push_str(&format!(
                "    <flowAccesses>\n        <enabled>{}</enabled>\n        <flow>{}</flow>\n    </flowAccesses>\n",
                fl.enabled, xml_esc(&fl.name)
            ));
        }
        if !self.is_profile {
            out.push_str(&format!(
                "    <hasActivationRequired>{}</hasActivationRequired>\n",
                self.has_activation_required
            ));
            if !self.label.is_empty() {
                out.push_str(&format!("    <label>{}</label>\n", xml_esc(&self.label)));
            }
        }
        for o in &self.object_perms {
            out.push_str(&format!(
                "    <objectPermissions>\n        <allowCreate>{}</allowCreate>\n        <allowDelete>{}</allowDelete>\n        <allowEdit>{}</allowEdit>\n        <allowRead>{}</allowRead>\n        <modifyAllRecords>{}</modifyAllRecords>\n        <object>{}</object>\n        <viewAllRecords>{}</viewAllRecords>\n    </objectPermissions>\n",
                o.allow_create, o.allow_delete, o.allow_edit, o.allow_read, o.modify_all_records, xml_esc(&o.object), o.view_all_records
            ));
        }
        for p in &self.page_accesses {
            out.push_str(&format!(
                "    <pageAccesses>\n        <apexPage>{}</apexPage>\n        <enabled>{}</enabled>\n    </pageAccesses>\n",
                xml_esc(&p.name), p.enabled
            ));
        }
        for rt in &self.record_type_visibilities {
            out.push_str(&format!(
                "    <recordTypeVisibilities>\n        <default>{}</default>\n        <recordType>{}</recordType>\n        <visible>{}</visible>\n    </recordTypeVisibilities>\n",
                rt.default_rt, xml_esc(&rt.record_type), rt.visible
            ));
        }
        for t in &self.tab_settings {
            out.push_str(&format!(
                "    <tabSettings>\n        <tab>{}</tab>\n        <visibility>{}</visibility>\n    </tabSettings>\n",
                xml_esc(&t.tab), xml_esc(&t.visibility)
            ));
        }
        for u in &self.user_permissions {
            out.push_str(&format!(
                "    <userPermissions>\n        <enabled>{}</enabled>\n        <name>{}</name>\n    </userPermissions>\n",
                u.enabled, xml_esc(&u.name)
            ));
        }
        out.push_str(&format!("</{root_tag}>\n"));
        out
    }

    pub fn bulk_set_fields(&mut self, object_prefix: Option<&str>, readable: bool, editable: bool) {
        for f in &mut self.field_perms {
            let matches = object_prefix
                .map(|p| f.field.starts_with(&format!("{p}.")))
                .unwrap_or(true);
            if matches {
                f.readable = readable;
                f.editable = editable;
            }
        }
    }

    #[allow(dead_code)]
    pub fn merge_from(&mut self, other: &PermissionDocument) {
        merge_named(&mut self.class_accesses, &other.class_accesses);
        merge_named(&mut self.flow_accesses, &other.flow_accesses);
        merge_named(&mut self.custom_permissions, &other.custom_permissions);
        merge_named(&mut self.page_accesses, &other.page_accesses);
        merge_named(&mut self.custom_metadata_accesses, &other.custom_metadata_accesses);
        merge_named(&mut self.custom_setting_accesses, &other.custom_setting_accesses);
        merge_named(&mut self.user_permissions, &other.user_permissions);
        for f in &other.field_perms {
            if let Some(ex) = self.field_perms.iter_mut().find(|x| x.field == f.field) {
                ex.readable |= f.readable;
                ex.editable |= f.editable;
            } else {
                self.field_perms.push(f.clone());
            }
        }
        for o in &other.object_perms {
            if let Some(ex) = self.object_perms.iter_mut().find(|x| x.object == o.object) {
                ex.allow_read |= o.allow_read;
                ex.allow_create |= o.allow_create;
                ex.allow_edit |= o.allow_edit;
                ex.allow_delete |= o.allow_delete;
                ex.view_all_records |= o.view_all_records;
                ex.modify_all_records |= o.modify_all_records;
            } else {
                self.object_perms.push(o.clone());
            }
        }
    }

    pub fn grant_component(&mut self, rel_path: &str) -> Result<String, String> {
        let norm = rel_path.replace('\\', "/");
        let lower = norm.to_ascii_lowercase();
        let file_name = Path::new(&norm)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if lower.ends_with(".cls") {
            let name = file_name.trim_end_matches(".cls").to_string();
            upsert_named(&mut self.class_accesses, &name, true);
            return Ok(format!("Granted ApexClass `{name}`"));
        }
        if lower.ends_with(".flow-meta.xml") {
            let name = file_name.trim_end_matches(".flow-meta.xml").to_string();
            upsert_named(&mut self.flow_accesses, &name, true);
            return Ok(format!("Granted Flow `{name}`"));
        }
        if lower.ends_with(".custompermission-meta.xml") {
            let name = file_name.trim_end_matches(".customPermission-meta.xml").trim_end_matches(".custompermission-meta.xml").to_string();
            upsert_named(&mut self.custom_permissions, &name, true);
            return Ok(format!("Granted CustomPermission `{name}`"));
        }
        if lower.ends_with(".tab-meta.xml") {
            let name = file_name.trim_end_matches(".tab-meta.xml").to_string();
            if let Some(ex) = self.tab_settings.iter_mut().find(|t| t.tab == name) {
                ex.visibility = "Visible".to_string();
            } else {
                self.tab_settings.push(TabPermEntry {
                    tab: name.clone(),
                    visibility: "Visible".to_string(),
                });
            }
            return Ok(format!("Granted Tab `{name}`"));
        }
        if lower.ends_with(".page") {
            let name = file_name.trim_end_matches(".page").to_string();
            upsert_named(&mut self.page_accesses, &name, true);
            return Ok(format!("Granted Visualforce Page `{name}`"));
        }
        if lower.ends_with(".app-meta.xml") {
            let name = file_name.trim_end_matches(".app-meta.xml").to_string();
            if let Some(ex) = self.application_visibilities.iter_mut().find(|a| a.application == name) {
                ex.visible = true;
            } else {
                self.application_visibilities.push(AppPermEntry {
                    application: name.clone(),
                    visible: true,
                    default_app: false,
                });
            }
            return Ok(format!("Granted Application `{name}`"));
        }
        if lower.ends_with(".field-meta.xml") {
            let field_api = file_name.trim_end_matches(".field-meta.xml");
            let obj_name = Path::new(&norm)
                .ancestors()
                .nth(2)
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("Account");
            let full_field = format!("{obj_name}.{field_api}");
            if let Some(ex) = self.field_perms.iter_mut().find(|f| f.field == full_field) {
                ex.readable = true;
                ex.editable = true;
            } else {
                self.field_perms.push(FieldPermEntry {
                    field: full_field.clone(),
                    readable: true,
                    editable: true,
                });
            }
            return Ok(format!("Granted Field `{full_field}` (Read + Edit)"));
        }
        if lower.ends_with(".object-meta.xml") {
            let obj_name = file_name.trim_end_matches(".object-meta.xml").to_string();
            if let Some(ex) = self.object_perms.iter_mut().find(|o| o.object == obj_name) {
                ex.allow_read = true;
                ex.allow_create = true;
                ex.allow_edit = true;
            } else {
                self.object_perms.push(ObjectPermEntry {
                    object: obj_name.clone(),
                    allow_read: true,
                    allow_create: true,
                    allow_edit: true,
                    ..Default::default()
                });
            }
            return Ok(format!("Granted Object `{obj_name}`"));
        }
        if lower.ends_with(".recordtype-meta.xml") {
            let rt_api = file_name.trim_end_matches(".recordType-meta.xml").trim_end_matches(".recordtype-meta.xml");
            let obj_name = Path::new(&norm)
                .ancestors()
                .nth(2)
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("Account");
            let full_rt = format!("{obj_name}.{rt_api}");
            if let Some(ex) = self.record_type_visibilities.iter_mut().find(|r| r.record_type == full_rt) {
                ex.visible = true;
            } else {
                self.record_type_visibilities.push(RecordTypePermEntry {
                    record_type: full_rt.clone(),
                    visible: true,
                    default_rt: false,
                });
            }
            return Ok(format!("Granted RecordType `{full_rt}`"));
        }
        Err(format!("Unsupported metadata file for Grant Access: {rel_path}"))
    }
}

pub fn list_permission_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if (name.ends_with(".permissionset-meta.xml") || name.ends_with(".profile-meta.xml"))
            && let Ok(rel) = entry.path().strip_prefix(root) {
                files.push(rel.to_string_lossy().replace('\\', "/"));
            }
    }
    files.sort();
    files
}

pub fn create_new_permission_set(root: &Path, api_name: &str, label: &str) -> Result<String, String> {
    let clean = api_name.trim();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("API Name must be alphanumeric/underscores only.".to_string());
    }
    let rel = format!("force-app/main/default/permissionsets/{clean}.permissionset-meta.xml");
    let abs = root.join(&rel);
    if abs.exists() {
        return Err(format!("Permission Set `{rel}` already exists."));
    }
    if let Some(p) = abs.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let doc = PermissionDocument {
        rel_path: rel.clone(),
        label: if label.trim().is_empty() { clean.to_string() } else { label.trim().to_string() },
        ..Default::default()
    };
    fs::write(&abs, doc.to_xml()).map_err(|e| e.to_string())?;
    Ok(rel)
}

pub fn fetch_org_object_fields(org: &str, sobject: &str) -> Result<Vec<String>, String> {
    let json = sf_api().rest_json(
        org,
        "GET",
        &format!("sobjects/{}/describe/", url_encode(sobject)),
        None,
    )?;
    let fields = json
        .get("fields")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|f| f.get("name").and_then(|v| v.as_str()))
                .map(|n| format!("{sobject}.{n}"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(fields)
}

pub fn import_git_changed_components(root: &Path, doc: &mut PermissionDocument) -> Result<usize, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(["diff", "--name-only", "HEAD"]).current_dir(root);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut imported = 0usize;
    for line in stdout.lines() {
        if doc.grant_component(line.trim()).is_ok() {
            imported += 1;
        }
    }
    Ok(imported)
}

pub fn is_grantable_metadata_file(rel_path: &str) -> bool {
    let l = rel_path.to_ascii_lowercase();
    l.ends_with(".cls")
        || l.ends_with(".field-meta.xml")
        || l.ends_with(".object-meta.xml")
        || l.ends_with(".flow-meta.xml")
        || l.ends_with(".tab-meta.xml")
        || l.ends_with(".custompermission-meta.xml")
        || l.ends_with(".page")
        || l.ends_with(".app-meta.xml")
        || l.ends_with(".recordtype-meta.xml")
}

fn upsert_named(list: &mut Vec<NamedToggleEntry>, name: &str, enabled: bool) {
    if let Some(ex) = list.iter_mut().find(|x| x.name == name) {
        ex.enabled = enabled;
    } else {
        list.push(NamedToggleEntry {
            name: name.to_string(),
            enabled,
        });
    }
}

#[allow(dead_code)]
fn merge_named(dst: &mut Vec<NamedToggleEntry>, src: &[NamedToggleEntry]) {
    let mut seen: HashSet<String> = dst.iter().map(|x| x.name.clone()).collect();
    for item in src {
        if seen.contains(&item.name) {
            if let Some(ex) = dst.iter_mut().find(|x| x.name == item.name) {
                ex.enabled |= item.enabled;
            }
        } else {
            seen.insert(item.name.clone());
            dst.push(item.clone());
        }
    }
}

fn extract_blocks(xml: &str, tag: &str) -> Vec<String> {
    let pat = format!(r"(?s)<{tag}>(.*?)</{tag}>");
    let Ok(re) = Regex::new(&pat) else {
        return Vec::new();
    };
    re.captures_iter(xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect()
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let pat = format!(r"(?s)<{tag}>(.*?)</{tag}>");
    let re = Regex::new(&pat).ok()?;
    re.captures(xml)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn extract_bool(xml: &str, tag: &str) -> bool {
    extract_tag(xml, tag)
        .map(|s| s.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips_permission_set_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PermissionSet xmlns="http://soap.sforce.com/2006/04/metadata">
    <classAccesses>
        <apexClass>AccountService</apexClass>
        <enabled>true</enabled>
    </classAccesses>
    <fieldPermissions>
        <editable>true</editable>
        <field>Account.Rating</field>
        <readable>true</readable>
    </fieldPermissions>
    <label>Sales Ops</label>
</PermissionSet>
"#;
        let mut doc = PermissionDocument::parse_xml("force-app/main/default/permissionsets/SalesOps.permissionset-meta.xml", xml);
        assert_eq!(doc.label, "Sales Ops");
        assert_eq!(doc.class_accesses.len(), 1);
        assert_eq!(doc.field_perms.len(), 1);
        doc.grant_component("force-app/main/default/flows/LeadRouting.flow-meta.xml").unwrap();
        let out = doc.to_xml();
        assert!(out.contains("<flow>LeadRouting</flow>"));
        assert!(out.contains("<apexClass>AccountService</apexClass>"));
    }
}
