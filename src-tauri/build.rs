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
    ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
