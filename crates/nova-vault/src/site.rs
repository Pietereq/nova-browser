//! Which saved logins may be filled on which page (D-020). Deliberately strict: the same host (with or without
//! a leading `www.`), the same port, and never a login saved for `https` on an `http` page.

use url::Url;

fn host(u: &Url) -> Option<String> {
    let h = u.host_str()?.to_ascii_lowercase();
    Some(h.strip_prefix("www.").map(str::to_string).unwrap_or(h))
}

/// True when the login saved for `entry_url` may be filled on `page_url`.
pub fn fills(entry_url: &str, page_url: &str) -> bool {
    let (Ok(e), Ok(p)) = (Url::parse(entry_url), Url::parse(page_url)) else { return false };
    // Never an https login on an http page.
    let scheme_ok = matches!((e.scheme(), p.scheme()), ("https", "https") | ("http", "http") | ("http", "https"));
    scheme_ok
        && host(&e).is_some()
        && host(&e) == host(&p)
        // `port()` is None for the scheme's default port, so an http login (port 80) matches its https page (443).
        && e.port() == p.port()
}

/// Host shown in lists: "example.com" (leading `www.` dropped), or the text itself if it is not a URL.
pub fn site_label(url: &str) -> String {
    Url::parse(url).ok().and_then(|u| host(&u)).unwrap_or_else(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_matching() {
        let yes = [
            ("https://example.com/login", "https://example.com/account?x=1"),
            ("https://www.example.com/", "https://example.com/"),
            ("https://example.com/", "https://WWW.Example.com/"),
            ("http://example.com/", "https://example.com/"),
            ("https://example.com:8443/", "https://example.com:8443/a"),
        ];
        for (e, p) in yes {
            assert!(fills(e, p), "{e} on {p}");
        }
        let no = [
            ("https://example.com/", "http://example.com/"),
            ("https://example.com/", "https://login.example.com/"),
            ("https://login.example.com/", "https://example.com/"),
            ("https://example.com/", "https://example.com.evil.test/"),
            ("https://example.com/", "https://evil-example.com/"),
            ("https://example.com/", "https://example.com:8443/"),
            ("https://example.com/", "file:///C:/example.com"),
            ("https://example.com/", "data:text/html,example.com"),
            ("https://example.com/", "not a url"),
            ("not a url", "https://example.com/"),
        ];
        for (e, p) in no {
            assert!(!fills(e, p), "{e} must not fill {p}");
        }
    }

    #[test]
    fn labels() {
        assert_eq!(site_label("https://www.Example.com/login"), "example.com");
        assert_eq!(site_label("garbage"), "garbage");
    }
}
