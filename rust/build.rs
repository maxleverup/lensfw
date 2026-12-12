// D:\Codex Project\QuickLensTranslate\rust\build.rs
// Language: Rust | File: rust/build.rs | Runtime: Cargo Build Script | Target: Win32 Resource Embedding

fn main() {
    println!("cargo:rerun-if-changed=../Assets/app.ico");
    println!("cargo:rerun-if-changed=../app.manifest");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon("../Assets/app.ico");
        res.set_manifest_file("../app.manifest");
        res.set("ProductName", "QuickLensTranslate");
        res.set("FileDescription", "QuickLensTranslate — Instant Screen Image Translator");
        res.set("LegalCopyright", "All Rights Reserved");
        res.compile().expect("failed to compile Windows resources");
    }
}
