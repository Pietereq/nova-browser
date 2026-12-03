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
        "window_set_caption_buttons",
        "browser_state",
        "content_set_rect",
        "content_set_overlay",
        "content_capture",
        "tab_new",
        "tab_navigate",
        "tab_activate",
        "tab_close",
        "tab_move",
        "tab_set_pinned",
        "tab_history",
        "tab_shortcut",
        "history_search",
        "history_list",
        "history_delete",
        "history_clear",
        "bookmarks_list",
        "bookmark_toggle_active",
        "bookmark_remove",
        "bookmark_rename",
        "suggest",
        "workspace_create",
        "workspace_update",
        "workspace_delete",
        "workspace_switch",
        "tab_move_to_workspace",
        "group_create",
        "group_update",
        "tab_set_group",
        "group_ungroup",
        "group_close",
        "session_start_fresh",
    ]));
    // Custom manifest: Common Controls v6 + Windows 10/11 supportedOS (see the file for why).
    let attributes = attributes.windows_attributes(
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app-manifest.xml")),
    );
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
