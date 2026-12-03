fn main() {
    // Every app command must be declared here: it then needs an explicit `allow-*` permission in
    // capabilities/, so nothing is callable unless granted.
    let attributes = tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "app_info",
        "ui_ready",
        "log_from_ui",
        "settings_get",
        "settings_update",
        "profiles_list",
        "profile_create",
        "profile_rename",
        "profile_delete",
        "view_create",
        "view_navigate",
        "view_close",
        "view_set_bounds",
        "view_set_visible",
        "window_set_caption_buttons",
        "view_history",
        "view_capture",
    ]));
    // Custom manifest: Common Controls v6 + Windows 10/11 supportedOS (see the file for why).
    let attributes = attributes.windows_attributes(
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app-manifest.xml")),
    );
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
