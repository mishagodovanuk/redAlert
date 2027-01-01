//! Declares our commands, so they are subject to the capability system.

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "call",
        "open_page",
        "open_claim",
        "open_credit",
        "open_releases",
        "keep_open",
        "close_window",
    ]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)) {
        println!("cargo::error={e:#}");
    }
}
