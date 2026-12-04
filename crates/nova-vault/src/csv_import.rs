//! Password CSV files exported by other browsers and managers (D-006). Columns are found by header name:
//! Chrome/Edge (`name,url,username,password,note`), Firefox (`url,username,password,...`), Bitwarden
//! (`name,notes,login_uri,login_username,login_password,...`). Values are copied into zeroizing entries.

use crate::{EntryInput, Result, VaultError};

/// The CSV file may not be larger than this.
pub const MAX_CSV_BYTES: usize = 32 * 1024 * 1024;

/// Returns the rows that have a site and a password, and how many rows were left out.
pub fn parse_csv(text: &str) -> Result<(Vec<EntryInput>, u32)> {
    if text.len() > MAX_CSV_BYTES {
        return Err(VaultError::Invalid { field: "file", message: "file too large".into() });
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|_| VaultError::Invalid { field: "file", message: "not a CSV file".into() })?
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let col = |names: &[&str]| names.iter().find_map(|n| headers.iter().position(|h| h == n));
    let url = col(&["url", "login_uri", "website", "web site"]);
    let pass = col(&["password", "login_password"]);
    let (Some(url), Some(pass)) = (url, pass) else {
        return Err(VaultError::Invalid { field: "file", message: "no url/password columns".into() });
    };
    let user = col(&["username", "login_username", "login", "user"]);
    let title = col(&["name", "title"]);
    let notes = col(&["note", "notes", "comment"]);
    let mut rows = vec![];
    let mut skipped = 0;
    for rec in rdr.records() {
        let Ok(rec) = rec else {
            skipped += 1;
            continue;
        };
        let get = |i: Option<usize>| i.and_then(|i| rec.get(i)).unwrap_or_default().to_string();
        let e = EntryInput {
            title: get(title),
            url: get(Some(url)),
            username: get(user),
            password: get(Some(pass)),
            notes: get(notes),
        };
        if e.url.trim().is_empty() || e.password.is_empty() {
            skipped += 1;
        } else {
            rows.push(e);
        }
    }
    Ok((rows, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_firefox_bitwarden() {
        let chrome = "\u{feff}name,url,username,password,note\nExample,https://example.com/login,jan,p@ss\"1,\n,,x,y,\nBez hasła,https://a.example/,u,,\n";
        let (r, skipped) = parse_csv(chrome).unwrap();
        assert_eq!((r.len(), skipped), (1, 2));
        assert_eq!(
            (r[0].title.as_str(), r[0].username.as_str(), r[0].password.as_str()),
            ("Example", "jan", "p@ss\"1")
        );

        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\"https://mozilla.org\",\"a\",\"b,c\",,\"\",\"{1}\"\n";
        let (r, _) = parse_csv(firefox).unwrap();
        assert_eq!((r[0].url.as_str(), r[0].password.as_str()), ("https://mozilla.org", "b,c"));

        let bw = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,GitHub,moja notatka,,0,https://github.com/login,me,secret,\n";
        let (r, _) = parse_csv(bw).unwrap();
        assert_eq!(
            (r[0].title.as_str(), r[0].notes.as_str(), r[0].username.as_str()),
            ("GitHub", "moja notatka", "me")
        );
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse_csv("a,b\n1,2\n").is_err());
        assert!(parse_csv("").is_err());
    }
}
