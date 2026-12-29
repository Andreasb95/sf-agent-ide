fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/billes-ide.ico");
        let mut res = winres::WindowsResource::new();
        res.set("ProductName", "Bille's IDE");
        res.set(
            "FileDescription",
            "Bille's IDE — Agent-first Salesforce & Polyglot Studio",
        );
        res.set("CompanyName", "Bille");
        res.set("LegalCopyright", "Copyright (c) 2026 Bille");
        if std::path::Path::new("assets/billes-ide.ico").exists() {
            res.set_icon("assets/billes-ide.ico");
        }
        if let Err(err) = res.compile() {
            println!("cargo:warning=winres compile skipped/failed: {err}");
        }
    }
}
