// Menanam ikon dan info versi ke diskpilot.exe dan diskpilot-cli.exe (Windows).
fn main() {
    println!("cargo:rerun-if-changed=icon/diskpilot.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icon/diskpilot.ico");
        res.set("ProductName", "diskpilot");
        res.set("LegalCopyright", "Copyright 2026 giwdev. Apache-2.0");
        res.set("FileDescription", "diskpilot - pemeriksa disk portable");
        if let Err(e) = res.compile() {
            println!("cargo:warning=ikon tidak ditanam: {e}");
        }
    }
}
