use crate::sf_schema_cache::CachedSObjectSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeneratorKind {
    ApexTriggerHandler,
    ApexService,
    ApexTestClass,
    LwcBundle,
}

impl GeneratorKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ApexTriggerHandler => "Apex Trigger Handler",
            Self::ApexService => "Apex Service Class",
            Self::ApexTestClass => "Apex @isTest Class",
            Self::LwcBundle => "LWC Component Bundle",
        }
    }
}

pub fn generate_salesforce_artifact(
    kind: GeneratorKind,
    name: &str,
    sobject: &str,
    schema: Option<&CachedSObjectSchema>,
) -> Vec<(String, String)> {
    let clean_name = name.trim();
    let obj = if sobject.trim().is_empty() {
        "Account"
    } else {
        sobject.trim()
    };
    let field_list: String = schema
        .map(|s| {
            s.fields
                .iter()
                .take(5)
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Id, Name".to_string());

    match kind {
        GeneratorKind::ApexTriggerHandler => {
            let cls = format!("{clean_name}TriggerHandler");
            let code = format!(
                "public with sharing class {cls} {{\n    public static void beforeInsert(List<{obj}> newRecords) {{\n        for ({obj} rec : newRecords) {{\n            // TODO: validate {obj} fields\n        }}\n    }}\n\n    public static void afterUpdate(List<{obj}> newRecords, Map<Id, {obj}> oldMap) {{\n        // Bulkified post-update logic\n    }}\n}}\n"
            );
            vec![(format!("force-app/main/default/classes/{cls}.cls"), code)]
        }
        GeneratorKind::ApexService => {
            let code = format!(
                "public with sharing class {clean_name} {{\n    @AuraEnabled(cacheable=true)\n    public static List<{obj}> getRecent() {{\n        return [\n            SELECT {field_list}\n            FROM {obj}\n            WITH USER_MODE\n            LIMIT 25\n        ];\n    }}\n}}\n"
            );
            vec![(
                format!("force-app/main/default/classes/{clean_name}.cls"),
                code,
            )]
        }
        GeneratorKind::ApexTestClass => {
            let test_name = if clean_name.ends_with("Test") {
                clean_name.to_string()
            } else {
                format!("{clean_name}Test")
            };
            let code = format!(
                "@isTest\nprivate class {test_name} {{\n    @TestSetup\n    static void setupData() {{\n        // Insert {obj} test records\n    }}\n\n    @isTest\n    static void testHappyPath() {{\n        Test.startTest();\n        Assert.isTrue(true, 'Replace with domain assertion');\n        Test.stopTest();\n    }}\n}}\n"
            );
            vec![(
                format!("force-app/main/default/classes/{test_name}.cls"),
                code,
            )]
        }
        GeneratorKind::LwcBundle => {
            let camel = to_lwc_camel_case(clean_name);
            let js = format!(
                "import {{ LightningElement, wire }} from 'lwc';\n\nexport default class {camel} extends LightningElement {{\n    // Bound to {obj} ({field_list})\n}}\n"
            );
            let html = format!(
                "<template>\n    <lightning-card title=\"{camel}\" icon-name=\"standard:account\">\n        <div class=\"slds-p-around_medium\">\n            <p>{obj} component ready.</p>\n        </div>\n    </lightning-card>\n</template>\n"
            );
            vec![
                (format!("force-app/main/default/lwc/{camel}/{camel}.js"), js),
                (
                    format!("force-app/main/default/lwc/{camel}/{camel}.html"),
                    html,
                ),
            ]
        }
    }
}

fn to_lwc_camel_case(input: &str) -> String {
    let mut out = String::new();
    let mut cap_next = false;
    for (idx, ch) in input.trim().chars().enumerate() {
        if ch == '-' || ch == '_' || ch == ' ' {
            if !out.is_empty() {
                cap_next = true;
            }
        } else if idx == 0 || out.is_empty() {
            out.push(ch.to_ascii_lowercase());
            cap_next = false;
        } else if cap_next {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "customWidget".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_apex_service_and_lwc_bundle() {
        let svc = generate_salesforce_artifact(GeneratorKind::ApexService, "AccountLookup", "Account", None);
        assert_eq!(svc.len(), 1);
        assert!(svc[0].1.contains("WITH USER_MODE"));
        assert!(svc[0].1.contains("@AuraEnabled(cacheable=true)"));

        let lwc = generate_salesforce_artifact(GeneratorKind::LwcBundle, "account-summary", "Account", None);
        assert_eq!(lwc.len(), 2);
        assert!(lwc[0].0.ends_with("accountSummary.js"));
        assert!(lwc[1].0.ends_with("accountSummary.html"));
    }
}
