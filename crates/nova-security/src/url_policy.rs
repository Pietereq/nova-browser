//! What the address bar accepts and which navigations a content view may perform.

use url::Url;

/// Why a navigation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    /// `javascript:` URLs typed or navigated to at top level.
    JavascriptUrl,
    /// `file:` is only reachable through an explicit user action (not implemented yet).
    LocalFile,
    /// A scheme that would launch another application (mailto:, ms-settings:, …). Needs a user prompt.
    ExternalProtocol,
    /// Schemes known to have been abused for code execution on Windows.
    DangerousProtocol,
    /// Anything not parseable as a URL.
    Malformed,
}

impl BlockReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::JavascriptUrl => "javascript-url",
            Self::LocalFile => "local-file",
            Self::ExternalProtocol => "external-protocol",
            Self::DangerousProtocol => "dangerous-protocol",
            Self::Malformed => "malformed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationDecision {
    Allow,
    Block(BlockReason),
}

/// Schemes abused for remote code execution or credential theft on Windows (blocked, not even prompted).
const DANGEROUS_SCHEMES: &[&str] = &[
    "ms-msdt",
    "search-ms",
    "search",
    "ms-officecmd",
    "ms-word",
    "ms-excel",
    "ms-powerpoint",
    "ms-cxh",
    "ms-cxh-full",
    "ms-appinstaller",
    "ms-search",
    "vbscript",
    "jar",
];

/// Decides whether a content view may navigate (top-level or frame) to `uri`.
pub fn check_navigation(uri: &str) -> NavigationDecision {
    let Ok(url) = Url::parse(uri) else {
        return NavigationDecision::Block(BlockReason::Malformed);
    };
    match url.scheme() {
        "http" | "https" | "blob" | "data" | "chrome-extension" => NavigationDecision::Allow,
        "about" if matches!(url.path(), "blank" | "srcdoc") => NavigationDecision::Allow,
        "javascript" => NavigationDecision::Block(BlockReason::JavascriptUrl),
        "file" => NavigationDecision::Block(BlockReason::LocalFile),
        s if DANGEROUS_SCHEMES.contains(&s) => NavigationDecision::Block(BlockReason::DangerousProtocol),
        _ => NavigationDecision::Block(BlockReason::ExternalProtocol),
    }
}

/// Turns address-bar text into a URL: a URL, a bare host, or a search query.
/// `search_template` must contain `{query}`.
pub fn resolve_address_input(input: &str, search_template: &str) -> Result<Url, BlockReason> {
    let text = input.trim();
    if text.is_empty() {
        return Err(BlockReason::Malformed);
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("javascript:") {
        return Err(BlockReason::JavascriptUrl);
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Url::parse(text).map_err(|_| BlockReason::Malformed);
    }
    if lower == "about:blank" {
        return Url::parse("about:blank").map_err(|_| BlockReason::Malformed);
    }
    // Some other explicit scheme ("mailto:x", "file:///c:/") — never navigated from the address bar here.
    if let Ok(u) = Url::parse(text) {
        if !text.contains(' ') && u.has_host() || matches!(u.scheme(), "mailto" | "file" | "tel") {
            return match check_navigation(u.as_str()) {
                NavigationDecision::Allow => Ok(u),
                NavigationDecision::Block(r) => Err(r),
            };
        }
    }
    if looks_like_host(text) {
        if let Ok(u) = Url::parse(&format!("https://{text}")) {
            return Ok(u);
        }
    }
    search_url(text, search_template)
}

/// The search address for `query` (form-encoded into `{query}` of `search_template`).
pub fn search_url(query: &str, search_template: &str) -> Result<Url, BlockReason> {
    let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    let url = Url::parse(&search_template.replace("{query}", &query)).map_err(|_| BlockReason::Malformed)?;
    match check_navigation(url.as_str()) {
        NavigationDecision::Allow => Ok(url),
        NavigationDecision::Block(r) => Err(r),
    }
}

fn looks_like_host(text: &str) -> bool {
    if text.contains(char::is_whitespace) {
        return false;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let host_no_port = host
        .rsplit_once(':')
        .map(|(h, p)| if p.chars().all(|c| c.is_ascii_digit()) { h } else { host })
        .unwrap_or(host);
    host_no_port == "localhost"
        || (host_no_port.contains('.')
            && !host_no_port.starts_with('.')
            && !host_no_port.ends_with('.')
            && host_no_port.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-'))
}

/// Privacy-preserving form of a URL for logs: scheme + host only (no path, query, credentials).
pub fn url_for_log(uri: &str) -> String {
    match Url::parse(uri) {
        Ok(u) => match u.host_str() {
            Some(h) => format!("{}://{}", u.scheme(), h),
            None => format!("{}:", u.scheme()),
        },
        Err(_) => "<malformed>".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DDG: &str = "https://duckduckgo.com/?q={query}";

    #[test]
    fn navigation_policy_table() {
        use BlockReason::*;
        let cases = [
            ("https://example.com/", NavigationDecision::Allow),
            ("http://example.com/", NavigationDecision::Allow),
            ("about:blank", NavigationDecision::Allow),
            ("data:text/html,hi", NavigationDecision::Allow),
            ("blob:https://example.com/123", NavigationDecision::Allow),
            ("chrome-extension://abc/popup.html", NavigationDecision::Allow),
            ("about:settings", NavigationDecision::Block(ExternalProtocol)),
            ("javascript:alert(1)", NavigationDecision::Block(JavascriptUrl)),
            ("JaVaScRiPt:alert(1)", NavigationDecision::Block(JavascriptUrl)),
            ("file:///C:/Windows/win.ini", NavigationDecision::Block(LocalFile)),
            ("ms-msdt:/id PCWDiagnostic", NavigationDecision::Block(DangerousProtocol)),
            ("search-ms:query=x", NavigationDecision::Block(DangerousProtocol)),
            ("mailto:a@b.c", NavigationDecision::Block(ExternalProtocol)),
            ("ms-settings:privacy", NavigationDecision::Block(ExternalProtocol)),
            ("not a url", NavigationDecision::Block(Malformed)),
        ];
        for (input, expected) in cases {
            assert_eq!(check_navigation(input), expected, "{input}");
        }
    }

    #[test]
    fn address_input_resolution() {
        let ok = |i: &str| resolve_address_input(i, DDG).unwrap().to_string();
        assert_eq!(ok("https://example.com"), "https://example.com/");
        assert_eq!(ok("  example.com  "), "https://example.com/");
        assert_eq!(ok("example.com/path?x=1"), "https://example.com/path?x=1");
        assert_eq!(ok("localhost:3000"), "https://localhost:3000/");
        assert_eq!(ok("sub.domain.co.uk:8443/a"), "https://sub.domain.co.uk:8443/a");
        assert_eq!(ok("rust lang"), "https://duckduckgo.com/?q=rust+lang");
        assert_eq!(ok("what is 2+2?"), "https://duckduckgo.com/?q=what+is+2%2B2%3F");
        assert_eq!(ok("hello"), "https://duckduckgo.com/?q=hello");
        assert_eq!(ok("zażółć gęślą"), "https://duckduckgo.com/?q=za%C5%BC%C3%B3%C5%82%C4%87+g%C4%99%C5%9Bl%C4%85");
        assert_eq!(ok("about:blank"), "about:blank");
    }

    #[test]
    fn address_input_blocks() {
        assert_eq!(resolve_address_input("javascript:alert(1)", DDG), Err(BlockReason::JavascriptUrl));
        assert_eq!(resolve_address_input("file:///C:/x.txt", DDG), Err(BlockReason::LocalFile));
        assert_eq!(resolve_address_input("mailto:a@b.c", DDG), Err(BlockReason::ExternalProtocol));
        assert_eq!(resolve_address_input("   ", DDG), Err(BlockReason::Malformed));
    }

    #[test]
    fn log_form_strips_path_query_and_credentials() {
        assert_eq!(url_for_log("https://user:pw@bank.example/acct?id=42#x"), "https://bank.example");
        assert_eq!(url_for_log("about:blank"), "about:");
        assert_eq!(url_for_log("nonsense"), "<malformed>");
    }
}
