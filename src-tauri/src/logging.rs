//! Diagnostic logging: daily-rotated files (7 kept) + stderr in debug builds.
//!
//! Log hygiene rules (see docs/SECURITY.md): never log secrets (use `nova_security::Secret`), never log full
//! URLs (use `nova_security::url_for_log`, scheme + host only), never log page content.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

pub fn init(log_dir: &Path) -> Option<WorkerGuard> {
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("nova")
        .filename_suffix("log")
        .max_log_files(7)
        .build(log_dir)
        .ok()?;
    let (file_writer, guard) = tracing_appender::non_blocking(appender);
    let default_level = if cfg!(debug_assertions) { "debug" } else { "info" };
    let filter = EnvFilter::try_from_env("NOVA_LOG")
        .unwrap_or_else(|_| EnvFilter::new(format!("{default_level},tao=warn,wry=warn,tauri=info")));
    let file_layer = fmt::layer().with_writer(file_writer).with_ansi(false).with_target(true);
    let stderr_layer = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr).with_target(false));
    tracing_subscriber::registry().with(filter).with(file_layer).with(stderr_layer).try_init().ok()?;

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "panic");
        default_hook(info);
    }));
    Some(guard)
}

/// Truncates and strips control characters from UI-supplied log text.
pub fn sanitize_ui_message(msg: &str) -> String {
    msg.chars().filter(|c| !c.is_control() || *c == ' ').take(500).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn ui_messages_are_sanitized() {
        let s = super::sanitize_ui_message(&format!("line1\nline2\u{1b}[31m{}", "x".repeat(1000)));
        assert!(!s.contains('\n') && !s.contains('\u{1b}'));
        assert_eq!(s.chars().count(), 500);
    }
}
