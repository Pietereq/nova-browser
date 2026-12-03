fn main() {
    // Declaring app commands generates `allow-<cmd>` permissions, so commands are
    // only callable from webviews whose capability grants them (the UI webview).
    let attributes = tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "new_tab",
            "activate_tab",
            "close_tab",
            "navigate",
            "go_back",
            "go_forward",
            "reload",
            "list_tabs",
            "suspend_tab",
            "memory_snapshot",
            "list_extensions",
            "open_extension_popup",
        ]),
    );
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
