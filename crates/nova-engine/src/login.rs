//! Login capture for the "Save password?" prompt (D-020).
//!
//! Web messaging is enabled only so that this one script can report a submitted login. The script runs
//! before any page script, keeps `chrome.webview.postMessage` in a closure and removes `chrome.webview`
//! from the page, so page scripts never see the channel. Only the top frame reports. Whatever arrives is
//! treated as untrusted: the host takes the page address from WebView2 (never from the message), checks
//! the format and sizes here, and the app only offers a prompt for that page's own site.

use zeroize::Zeroize;

/// Injected with `AddScriptToExecuteOnDocumentCreated` into every document of content views.
pub const CAPTURE_SCRIPT: &str = r#"(() => {
  const c = window.chrome;
  const w = c && c.webview;
  if (!w) return;
  const post = window === window.top ? w.postMessage.bind(w) : null;
  try { delete c.webview; } catch (_) {}
  if (c.webview) { try { Object.defineProperty(c, 'webview', { value: undefined }); } catch (_) {} }
  if (!post) return;
  let last = 0;
  const shown = (e) => e && !e.disabled && e.getClientRects().length > 0;
  const grab = (root) => {
    const scope = root && root.querySelectorAll ? root : document;
    const p = [...scope.querySelectorAll('input[type=password]')].find((e) => shown(e) && e.value);
    if (!p) return;
    let u = '';
    for (const e of (p.form || document).querySelectorAll('input')) {
      if (e === p) break;
      if (/^(text|email|tel|)$/.test(e.type) && shown(e) && e.value) u = e.value;
    }
    const now = Date.now();
    if (now - last < 2000) return;
    last = now;
    post('nova-login&u=' + encodeURIComponent(u) + '&p=' + encodeURIComponent(p.value));
  };
  document.addEventListener('submit', (e) => grab(e.target), true);
  document.addEventListener('click', (e) => {
    const b = e.target && e.target.closest ? e.target.closest('button,input[type=submit]') : null;
    if (b && b.type === 'submit') grab(b.form);
  }, true);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && e.target && e.target.type === 'password') grab(e.target.form);
  }, true);
})();"#;

const MAX_MESSAGE: usize = 16 * 1024;
const MAX_USERNAME_CHARS: usize = 500;
const MAX_PASSWORD_CHARS: usize = 1000;

/// A password from a page. Never printed, zeroed when dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct PageSecret(String);

impl PageSecret {
    pub fn new(s: String) -> Self {
        Self(s)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PageSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Drop for PageSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Parses `nova-login&u=<percent-encoded>&p=<percent-encoded>`. Anything else is `None`.
pub fn parse_message(msg: &str) -> Option<(String, PageSecret)> {
    if msg.len() > MAX_MESSAGE {
        return None;
    }
    let rest = msg.strip_prefix("nova-login&u=")?;
    let (u, p) = rest.split_once("&p=")?;
    let username = decode(u)?;
    let password = PageSecret(decode(p)?);
    let ok = !password.0.is_empty()
        && password.0.chars().count() <= MAX_PASSWORD_CHARS
        && username.chars().count() <= MAX_USERNAME_CHARS
        && !username.chars().any(char::is_control);
    ok.then_some((username, password))
}

fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'&' => return None,
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|e| e.into_bytes().zeroize()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_encoded_login() {
        let (u, p) = parse_message("nova-login&u=jan%40example.com&p=p%26ss%3D%C5%BC%25").unwrap();
        assert_eq!(u, "jan@example.com");
        assert_eq!(p.expose(), "p&ss=ż%");
        assert_eq!(format!("{p:?}"), "[REDACTED]");
        let (u, _) = parse_message("nova-login&u=&p=x").unwrap();
        assert_eq!(u, "");
    }

    #[test]
    fn rejects_anything_else() {
        for m in [
            "",
            "hello",
            "nova-login&u=a",
            "nova-login&u=a&p=",
            "nova-login&u=a&p=%zz",
            "nova-login&u=a&p=%C5",
            "nova-login&u=a%0Ab&p=x",
            "nova-login&u=a&p=b&x=c",
        ] {
            assert!(parse_message(m).is_none(), "{m}");
        }
        let long = format!("nova-login&u=a&p={}", "x".repeat(1001));
        assert!(parse_message(&long).is_none());
        assert!(parse_message(&format!("nova-login&u=a&p={}", "x".repeat(20_000))).is_none());
    }
}
