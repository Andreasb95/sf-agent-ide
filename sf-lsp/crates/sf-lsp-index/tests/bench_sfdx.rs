use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sf_lsp_index::WorkspaceIndex;
use sf_lsp_parser::SourceKind;

fn create_multi_package_repo() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("sf_lsp_bench_{nanos}"));
    let pkg1 = root.join("force-app/main/default");
    let pkg2 = root.join("core-pkg/main/default");

    fs::create_dir_all(pkg1.join("classes")).expect("pkg1 classes");
    fs::create_dir_all(pkg2.join("classes")).expect("pkg2 classes");
    fs::create_dir_all(pkg1.join("objects/Account/fields")).expect("fields");

    fs::write(
        root.join("sfdx-project.json"),
        r#"{"packageDirectories":[{"path":"force-app","default":true},{"path":"core-pkg"}]}"#,
    )
    .expect("sfdx-project.json");

    for i in 0..200 {
        let dir = if i % 2 == 0 {
            pkg1.join("classes")
        } else {
            pkg2.join("classes")
        };
        let code = format!(
            "public with sharing class Service{i} {{\n    @AuraEnabled(cacheable=true)\n    public static String getItem{i}(String key) {{ return key; }}\n}}"
        );
        fs::write(dir.join(format!("Service{i}.cls")), code).expect("write cls");
    }

    for i in 0..100 {
        let dir = if i % 2 == 0 {
            pkg1.join(format!("lwc/widget{i}"))
        } else {
            pkg2.join(format!("lwc/widget{i}"))
        };
        fs::create_dir_all(&dir).expect("lwc dir");
        fs::write(
            dir.join(format!("widget{i}.js")),
            format!(
                "import {{ LightningElement, api, wire }} from 'lwc';\nimport getItem from '@salesforce/apex/Service{i}.getItem{i}';\nexport default class Widget{i} extends LightningElement {{\n    @api recordId;\n    @wire(getItem, {{ key: '$recordId' }}) data;\n}}"
            ),
        )
        .expect("write js");
        fs::write(
            dir.join(format!("widget{i}.html")),
            "<template><p>{recordId}</p></template>",
        )
        .expect("write html");
    }

    for i in 0..50 {
        fs::write(
            pkg1.join(format!("objects/Account/fields/Field_{i}__c.field-meta.xml")),
            format!("<CustomField><fullName>Field_{i}__c</fullName><type>Text</type></CustomField>"),
        )
        .expect("write field");
    }

    root
}

#[test]
fn benchmarks_multi_package_sfdx_indexing() {
    let root = create_multi_package_repo();
    let index = WorkspaceIndex::new();
    let stats = index.discover_and_index(&root).expect("discover_and_index");

    assert_eq!(stats.apex_files, 200);
    assert_eq!(stats.lwc_bundles, 100);
    assert_eq!(stats.sobjects, 1);

    let reindex_start = Instant::now();
    let changed = index.reindex_source(
        &root.join("force-app/main/default/classes/Service0.cls"),
        SourceKind::Apex,
        "public with sharing class Service0 {\n    @AuraEnabled\n    public static String getItem0(String key) { return key; }\n}",
    );
    let reindex_us = reindex_start.elapsed().as_micros();
    assert!(changed);

    println!(
        "Multi-package SFDX cold index: {} files in {} ms | Incremental Apex reindex: {} us",
        stats.files_indexed, stats.elapsed_ms, reindex_us
    );

    let _ = fs::remove_dir_all(&root);
}
