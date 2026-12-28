fn main() {
    println!("cargo:rerun-if-changed=assets/citelens.ico");
    println!("cargo:rerun-if-changed=assets/citelens.manifest");

    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    // Only embed Windows PE resources when the target OS is Windows
    // (guards cross-compilation from a Windows host to a non-Windows target).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/citelens.ico")
        .set_manifest_file("assets/citelens.manifest")
        .set("ProductName", "CiteLens")
        .set(
            "FileDescription",
            "CiteLens - Scholarly Question Search & Highlighted Journal Reader",
        )
        .set("CompanyName", "CiteLens Open Source (nobelalbert)")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 nobelalbert - MIT License",
        )
        .set("OriginalFilename", "CiteLens-Windows-x64.exe")
        .set("InternalName", "citelens");

    if let Err(err) = res.compile() {
        panic!("Failed to compile Windows PE resources: {err}");
    }
}
