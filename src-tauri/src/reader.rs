//! Reading mode (Stage 11, D-024). `reader.js` runs in the page and returns plain text blocks; this module
//! validates them (known kinds only, size limits) before the UI renders them as text. No page HTML reaches
//! the UI, so a hostile page cannot run script in NOVA's privileged UI.

use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::bridge;
use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};

const SCRIPT: &str = include_str!("reader.js");
const MAX_BLOCK_CHARS: usize = 20_000;
const MAX_TOTAL_CHARS: usize = 400_000;
const MAX_BLOCKS: usize = 1500;
/// Below this much paragraph text the page is not treated as an article.
const MIN_ARTICLE_CHARS: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ReaderKind {
    H2,
    H3,
    P,
    Li,
    Quote,
    Pre,
    Caption,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ReaderBlock {
    pub kind: ReaderKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReaderDoc {
    pub title: String,
    pub byline: String,
    pub published: String,
    pub site: String,
    pub lang: String,
    pub blocks: Vec<ReaderBlock>,
    pub words: u32,
    /// Reading time at 220 words per minute, at least 1.
    pub minutes: u32,
}

#[derive(Deserialize)]
struct RawBlock {
    kind: String,
    text: String,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    title: String,
    #[serde(default)]
    byline: String,
    #[serde(default)]
    published: String,
    #[serde(default)]
    site: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    blocks: Vec<RawBlock>,
}

fn clip(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(max).collect()
}

/// Parses the extractor's result (`ExecuteScript` JSON: a JSON string holding the document's JSON).
pub fn parse(script_result: &str) -> Result<ReaderDoc, &'static str> {
    let inner: String = serde_json::from_str(script_result).map_err(|_| "unexpected result")?;
    let raw: Raw = serde_json::from_str(&inner).map_err(|_| "unexpected result")?;
    let mut total = 0usize;
    let mut blocks = vec![];
    for b in raw.blocks.into_iter().take(MAX_BLOCKS) {
        let kind = match b.kind.as_str() {
            "h2" => ReaderKind::H2,
            "h3" => ReaderKind::H3,
            "p" => ReaderKind::P,
            "li" => ReaderKind::Li,
            "quote" => ReaderKind::Quote,
            "pre" => ReaderKind::Pre,
            "caption" => ReaderKind::Caption,
            _ => continue,
        };
        let text = clip(&b.text, MAX_BLOCK_CHARS);
        if text.trim().is_empty() {
            continue;
        }
        total += text.chars().count();
        if total > MAX_TOTAL_CHARS {
            break;
        }
        blocks.push(ReaderBlock { kind, text });
    }
    let body: usize = blocks
        .iter()
        .filter(|b| matches!(b.kind, ReaderKind::P | ReaderKind::Li | ReaderKind::Quote | ReaderKind::Pre))
        .map(|b| b.text.chars().count())
        .sum();
    if body < MIN_ARTICLE_CHARS {
        return Err("not an article");
    }
    let words = blocks.iter().map(|b| b.text.split_whitespace().count()).sum::<usize>() as u32;
    Ok(ReaderDoc {
        title: clip(raw.title.trim(), 300),
        byline: clip(raw.byline.trim(), 200),
        published: clip(raw.published.trim(), 40),
        site: clip(&raw.site, 200),
        lang: clip(&raw.lang, 20),
        blocks,
        words,
        minutes: words.div_ceil(220).max(1),
    })
}

/// Extracts the active page of `tab` as a reading-mode document.
#[tauri::command]
pub async fn tab_reader(app: AppHandle, core: State<'_, AppCore>, tab: nova_tabs::TabId) -> AppResult<ReaderDoc> {
    let view = core.browser().strip.get(tab).and_then(|t| t.view);
    let view = view.ok_or_else(|| AppError::new(ErrorCode::NotFound, "this tab has no loaded page"))?;
    let (tx, rx) = mpsc::channel();
    bridge::call(&app, move |h| {
        h.execute_script(view, SCRIPT, move |r| {
            let _ = tx.send(r);
        })
    })
    .await??;
    let r = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10)))
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Engine, "The page did not answer."))??;
    parse(&r).map_err(|why| match why {
        "not an article" => AppError::new(ErrorCode::Validation, "Ta strona nie wygląda na artykuł do czytania."),
        _ => AppError::new(ErrorCode::Engine, "Nie udało się odczytać treści strony."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(doc: serde_json::Value) -> String {
        serde_json::to_string(&doc.to_string()).unwrap()
    }

    #[test]
    fn keeps_known_kinds_and_rejects_short_pages() {
        let long = "Lorem ipsum dolor sit amet. ".repeat(20);
        let doc = parse(&wrap(serde_json::json!({
            "title": "T", "site": "example.com",
            "blocks": [
                {"kind": "h2", "text": "Intro"},
                {"kind": "p", "text": long},
                {"kind": "script", "text": "alert(1)"},
                {"kind": "li", "text": "  "},
                {"kind": "p", "text": "<b>not html</b>"}
            ]
        })))
        .unwrap();
        assert_eq!(doc.blocks.len(), 3, "unknown kinds and empty blocks dropped");
        assert_eq!(doc.blocks[2].text, "<b>not html</b>", "text is kept as text");
        assert_eq!(doc.minutes, 1);
        let short = parse(&wrap(serde_json::json!({"title": "x", "blocks": [{"kind": "p", "text": "short"}]})));
        assert_eq!(short, Err("not an article"));
        assert_eq!(parse("42"), Err("unexpected result"));
    }

    #[test]
    fn limits_sizes() {
        let huge = "a".repeat(MAX_BLOCK_CHARS + 50);
        let blocks: Vec<_> = (0..40).map(|_| serde_json::json!({"kind": "p", "text": huge})).collect();
        let doc = parse(&wrap(serde_json::json!({"blocks": blocks}))).unwrap();
        assert!(doc.blocks.iter().all(|b| b.text.chars().count() <= MAX_BLOCK_CHARS));
        assert!(doc.blocks.iter().map(|b| b.text.len()).sum::<usize>() <= MAX_TOTAL_CHARS);
    }
}
