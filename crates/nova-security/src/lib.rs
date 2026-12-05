//! Security primitives shared by every NOVA module. Pure Rust, no Tauri/WebView2 dependency.

pub mod secret;
pub mod url_policy;

pub use secret::Secret;
pub use url_policy::{
    check_navigation, resolve_address_input, search_url, url_for_log, BlockReason, NavigationDecision,
};
