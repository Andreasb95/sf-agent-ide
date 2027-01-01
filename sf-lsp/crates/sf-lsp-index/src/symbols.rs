use dashmap::DashMap;

use crate::ids::{CiName, FileId, LocationSpan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Global,
    Protected,
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApexMethodParam {
    pub name: String,
    pub ci_name: CiName,
    pub type_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApexMethodSymbol {
    pub name: String,
    pub ci_name: CiName,
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_aura_enabled: bool,
    pub is_cacheable: bool,
    pub return_type: String,
    pub params: Vec<ApexMethodParam>,
    pub span: LocationSpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApexFieldSymbol {
    pub name: String,
    pub ci_name: CiName,
    pub type_name: String,
    pub span: LocationSpan,
}

#[derive(Debug, Clone)]
pub struct ApexClassSymbol {
    pub name: String,
    pub ci_name: CiName,
    pub file: FileId,
    pub visibility: Visibility,
    pub superclass: Option<CiName>,
    pub interfaces: Vec<CiName>,
    pub methods: Vec<ApexMethodSymbol>,
    pub fields: Vec<ApexFieldSymbol>,
    pub span: LocationSpan,
    pub export_fingerprint: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SObjectFieldSymbol {
    pub api_name: String,
    pub ci_name: CiName,
    pub field_type: Option<String>,
    pub label: Option<String>,
    pub file: FileId,
}

#[derive(Debug, Clone)]
pub struct SObjectSymbol {
    pub api_name: String,
    pub ci_name: CiName,
    pub file: Option<FileId>,
    pub label: Option<String>,
    pub fields: DashMap<CiName, SObjectFieldSymbol>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LwcMemberKind {
    Property,
    Getter,
    Method,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LwcMember {
    pub name: String,
    pub kind: LwcMemberKind,
    pub is_api: bool,
    pub span: LocationSpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SalesforceImportKind {
    Apex {
        class_name: CiName,
        method_name: CiName,
    },
    Schema {
        object_name: CiName,
        field_name: Option<CiName>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalesforceImportSymbol {
    pub local_name: String,
    pub module_path: String,
    pub kind: SalesforceImportKind,
    pub span: LocationSpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireUsageSymbol {
    pub target_identifier: String,
    pub param_keys: Vec<(String, Option<String>)>,
    pub span: LocationSpan,
}

#[derive(Debug, Clone)]
pub struct LwcBundle {
    pub name: String,
    pub tag_name: String,
    pub js_file: Option<FileId>,
    pub html_file: Option<FileId>,
    pub css_file: Option<FileId>,
    pub meta_file: Option<FileId>,
    pub is_exposed: bool,
    pub members: Vec<LwcMember>,
    pub salesforce_imports: Vec<SalesforceImportSymbol>,
    pub wire_usages: Vec<WireUsageSymbol>,
    pub export_fingerprint: u64,
}
