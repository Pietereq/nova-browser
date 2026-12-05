//! Chrome extension packages for NOVA (D-002, D-022): CRX3 verification and unpacking, manifest reading,
//! permission summary, store links and update responses. Network and the engine live in the app.

mod cng;
mod manifest;
mod theme;

use std::io::Cursor;
use std::path::Path;

/// SHA-256 through Windows CNG, also used to check NOVA's own update downloads (D-034).
pub use cng::sha256;
pub use manifest::{added_permissions, read_manifest, Manifest, Permission};
pub use theme::{read_chrome_theme, ThemeColors};

/// Largest package accepted (download or file).
pub const MAX_CRX_BYTES: usize = 64 * 1024 * 1024;
/// Largest unpacked size (zip bomb guard).
pub const MAX_UNPACKED_BYTES: u64 = 256 * 1024 * 1024;
/// Chromium version announced to the stores' update services.
pub const PROD_VERSION: &str = "158.0";

#[derive(Debug, thiserror::Error)]
pub enum ExtError {
    #[error("not a CRX3 package: {0}")]
    Format(String),
    #[error("signature check failed: {0}")]
    Signature(String),
    #[error("bad manifest: {0}")]
    Manifest(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, ExtError>;

/// A Chrome extension id: 32 letters a–p.
pub fn is_extension_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Extension id derived from a DER public key (first 16 bytes of SHA-256, nibbles as a–p).
pub fn id_from_key(public_key: &[u8]) -> String {
    nibbles(&cng::sha256(public_key)[..16])
}

fn nibbles(b: &[u8]) -> String {
    b.iter().flat_map(|b| [b >> 4, b & 0xf]).map(|n| (b'a' + n) as char).collect()
}

/// Where an extension comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Store {
    Chrome,
    Edge,
}

impl Store {
    /// The store's update service (also the `update_url` of its extensions).
    pub fn update_url(self) -> &'static str {
        match self {
            Store::Chrome => "https://clients2.google.com/service/update2/crx",
            Store::Edge => "https://edge.microsoft.com/extensionwebstorebase/v1/crx",
        }
    }

    /// Download address of the current package of `id` (the service redirects to the file).
    pub fn download_url(self, id: &str) -> String {
        format!(
            "{}?response=redirect&prodversion={PROD_VERSION}&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc",
            self.update_url()
        )
    }
}

/// Recognizes an extension page of the Chrome Web Store or Edge Add-ons: `(store, id)`.
pub fn parse_store_link(url: &str) -> Option<(Store, String)> {
    let rest = url.trim().strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let store = match host {
        "chromewebstore.google.com" | "chrome.google.com" => Store::Chrome,
        "microsoftedge.microsoft.com" => Store::Edge,
        _ => return None,
    };
    let path = path.split(['?', '#']).next()?;
    let detail = match store {
        Store::Chrome => path.strip_prefix("detail/").or_else(|| path.strip_prefix("webstore/detail/"))?,
        Store::Edge => path.strip_prefix("addons/detail/")?,
    };
    let id = detail.split('/').find(|s| is_extension_id(s))?;
    Some((store, id.to_string()))
}

/// A checked CRX3 package.
#[derive(Debug, Clone)]
pub struct Verified {
    pub id: String,
    /// DER key of the publisher (its hash is the id).
    pub publisher_key: Vec<u8>,
    /// Valid RSA proofs (the publisher's and, for store packages, the store's).
    pub valid_signatures: usize,
}

/// Minimal protobuf reader for length-delimited fields (varints are skipped).
fn fields(mut b: &[u8]) -> Result<Vec<(u64, &[u8])>> {
    fn varint(b: &mut &[u8]) -> Result<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = b.split_first().ok_or_else(|| ExtError::Format("truncated varint".into()))?;
            *b = rest;
            v |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(ExtError::Format("varint too long".into()))
    }
    let mut out = vec![];
    while !b.is_empty() {
        let key = varint(&mut b)?;
        match key & 7 {
            2 => {
                let len = usize::try_from(varint(&mut b)?).map_err(|_| ExtError::Format("length".into()))?;
                if len > b.len() {
                    return Err(ExtError::Format("truncated field".into()));
                }
                out.push((key >> 3, &b[..len]));
                b = &b[len..];
            }
            0 => {
                varint(&mut b)?;
            }
            w => return Err(ExtError::Format(format!("unsupported wire type {w}"))),
        }
    }
    Ok(out)
}

/// Verifies a CRX3 package. The key whose hash is the declared id must have a valid RSA-SHA256 signature over
/// `"CRX3 SignedData\0" || len || signed_header || zip`. With `expected_id`, the id must also match (store installs).
/// Returns the check and the zip payload.
pub fn verify_crx<'a>(crx: &'a [u8], expected_id: Option<&str>) -> Result<(Verified, &'a [u8])> {
    if crx.len() > MAX_CRX_BYTES {
        return Err(ExtError::Format("package too large".into()));
    }
    if crx.len() < 12 || &crx[..4] != b"Cr24" {
        return Err(ExtError::Format("missing Cr24 header".into()));
    }
    let word = |i: usize| u32::from_le_bytes([crx[i], crx[i + 1], crx[i + 2], crx[i + 3]]);
    if word(4) != 3 {
        return Err(ExtError::Unsupported(format!("CRX version {} (only CRX3)", word(4))));
    }
    let hlen = word(8) as usize;
    let header = crx.get(12..12 + hlen).ok_or_else(|| ExtError::Format("truncated header".into()))?;
    let zip = &crx[12 + hlen..];
    let mut proofs = vec![];
    let mut signed: &[u8] = &[];
    for (f, v) in fields(header)? {
        match f {
            2 => proofs.push(v),
            10000 => signed = v,
            _ => {}
        }
    }
    let crx_id = fields(signed)?
        .into_iter()
        .find(|(f, _)| *f == 1)
        .map(|(_, v)| nibbles(v))
        .ok_or_else(|| ExtError::Format("no crx_id".into()))?;
    if let Some(want) = expected_id {
        if crx_id != want {
            return Err(ExtError::Signature(format!("package is {crx_id}, expected {want}")));
        }
    }
    let mut msg = Vec::with_capacity(20 + signed.len() + zip.len());
    msg.extend_from_slice(b"CRX3 SignedData\x00");
    msg.extend_from_slice(&(signed.len() as u32).to_le_bytes());
    msg.extend_from_slice(signed);
    msg.extend_from_slice(zip);
    let digest = cng::sha256(&msg);
    let (mut valid, mut owner) = (0, None);
    for proof in proofs {
        let pf = fields(proof)?;
        let (Some(key), Some(sig)) =
            (pf.iter().find(|(f, _)| *f == 1).map(|x| x.1), pf.iter().find(|(f, _)| *f == 2).map(|x| x.1))
        else {
            continue;
        };
        if cng::rsa_sha256_verify(key, &digest, sig) {
            valid += 1;
            if id_from_key(key) == crx_id {
                owner = Some(key.to_vec());
            }
        }
    }
    let publisher_key =
        owner.ok_or_else(|| ExtError::Signature("no valid signature by the key that owns this id".into()))?;
    Ok((Verified { id: crx_id, publisher_key, valid_signatures: valid }, zip))
}

/// Unpacks a verified zip into `dest` (replaced). Rejects paths leaving `dest` and more than
/// [`MAX_UNPACKED_BYTES`]. Writes the publisher key into `manifest.json` so the engine keeps the store id.
pub fn unpack(zip: &[u8], dest: &Path, publisher_key: &[u8]) -> Result<()> {
    use base64::Engine;
    let mut ar = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| ExtError::Format(e.to_string()))?;
    let mut total = 0u64;
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(|e| ExtError::Format(e.to_string()))?;
        if f.enclosed_name().is_none() {
            return Err(ExtError::Format(format!("unsafe path {:?}", f.name())));
        }
        total = total.saturating_add(f.size());
    }
    if total > MAX_UNPACKED_BYTES {
        return Err(ExtError::Format("unpacked size too large".into()));
    }
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    ar.extract(dest).map_err(|e| ExtError::Format(e.to_string()))?;
    // Chrome removes the store's metadata before loading; leftovers can break unpacked loading.
    let _ = std::fs::remove_dir_all(dest.join("_metadata"));
    let path = dest.join("manifest.json");
    let raw = std::fs::read_to_string(&path).map_err(|e| ExtError::Manifest(e.to_string()))?;
    let mut m: serde_json::Value =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| ExtError::Manifest(e.to_string()))?;
    m["key"] = serde_json::Value::String(base64::engine::general_purpose::STANDARD.encode(publisher_key));
    std::fs::write(&path, serde_json::to_vec_pretty(&m).unwrap_or_default())?;
    Ok(())
}

/// Copies an unpacked extension folder (no symlinks, size-limited) into `dest`.
pub fn copy_folder(src: &Path, dest: &Path) -> Result<()> {
    fn walk(src: &Path, dest: &Path, total: &mut u64) -> Result<()> {
        std::fs::create_dir_all(dest)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            let ty = e.file_type()?;
            let to = dest.join(e.file_name());
            if ty.is_symlink() {
                continue;
            } else if ty.is_dir() {
                walk(&e.path(), &to, total)?;
            } else {
                *total += e.metadata()?.len();
                if *total > MAX_UNPACKED_BYTES {
                    return Err(ExtError::Format("folder too large".into()));
                }
                std::fs::copy(e.path(), to)?;
            }
        }
        Ok(())
    }
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    walk(src, dest, &mut 0)
}

/// One `<app>` answer of an Omaha update check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub id: String,
    pub version: String,
    pub codebase: String,
}

/// Update check request for one extension.
pub fn update_check_url(update_url: &str, id: &str, version: &str) -> String {
    let sep = if update_url.contains('?') { '&' } else { '?' };
    format!("{update_url}{sep}response=updatecheck&prodversion={PROD_VERSION}&acceptformat=crx3&x=id%3D{id}%26v%3D{version}%26uc")
}

/// Reads an Omaha `gupdate` response. Returns an entry when the service offers a package (`status="ok"`
/// with a `codebase`); "noupdate" and errors give nothing.
pub fn parse_update_response(xml: &str) -> Vec<UpdateInfo> {
    fn attr(tag: &str, name: &str) -> Option<String> {
        let tag = &format!(" {tag}");
        let key = format!(" {name}=");
        let i = tag.find(&key)? + key.len();
        let q = tag[i..].chars().next()?;
        if q != '"' && q != '\'' {
            return None;
        }
        let rest = &tag[i + 1..];
        Some(rest[..rest.find(q)?].replace("&amp;", "&"))
    }
    let mut out = vec![];
    for app in xml.split("<app ").skip(1) {
        let app_tag = &app[..app.find('>').unwrap_or(app.len())];
        let Some(id) = attr(app_tag, "appid") else { continue };
        let Some(uc) = app.split("<updatecheck").nth(1) else { continue };
        let uc_tag = &uc[..uc.find('>').unwrap_or(uc.len())];
        if attr(uc_tag, "status").as_deref() != Some("ok") {
            continue;
        }
        if let (Some(codebase), Some(version)) = (attr(uc_tag, "codebase"), attr(uc_tag, "version")) {
            if codebase.starts_with("https://") {
                out.push(UpdateInfo { id, version, codebase });
            }
        }
    }
    out
}

/// Compares dotted versions ("1.10.2" > "1.9"). Non-numeric parts count as 0.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_links() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        assert_eq!(
            parse_store_link(&format!("https://chromewebstore.google.com/detail/ublock-origin-lite/{id}?hl=pl")),
            Some((Store::Chrome, id.into()))
        );
        assert_eq!(
            parse_store_link(&format!("https://chrome.google.com/webstore/detail/x/{id}")),
            Some((Store::Chrome, id.into()))
        );
        assert_eq!(
            parse_store_link(&format!("https://microsoftedge.microsoft.com/addons/detail/name/{id}")),
            Some((Store::Edge, id.into()))
        );
        assert_eq!(parse_store_link(&format!("http://chromewebstore.google.com/detail/x/{id}")), None);
        assert_eq!(parse_store_link(&format!("https://evil.example/detail/x/{id}")), None);
        assert_eq!(parse_store_link("https://chromewebstore.google.com/detail/x/notanid"), None);
    }

    #[test]
    fn update_response() {
        let xml = r#"<?xml version="1.0"?><gupdate xmlns="http://www.google.com/update2/response" protocol="2.0">
<app appid="aaaabbbbccccddddeeeeffffgggghhhh" status="ok"><updatecheck codebase="https://x.example/a.crx?a=1&amp;b=2" version="2.1.0" status="ok"/></app>
<app appid="ppppoooonnnnmmmmllllkkkkjjjjiiii" status="ok"><updatecheck status="noupdate"/></app>
<app appid="ppppoooonnnnmmmmllllkkkkjjjjiiia" status="ok"><updatecheck codebase="http://plain.example/a.crx" version="9" status="ok"/></app>
</gupdate>"#;
        let u = parse_update_response(xml);
        assert_eq!(u.len(), 1, "noupdate and plain http are ignored");
        assert_eq!(u[0].version, "2.1.0");
        assert_eq!(u[0].codebase, "https://x.example/a.crx?a=1&b=2");
    }

    #[test]
    fn versions() {
        assert!(version_newer("1.10.0", "1.9.9"));
        assert!(version_newer("2", "1.99"));
        assert!(!version_newer("1.0", "1.0.0"));
        assert!(!version_newer("1.2", "1.10"));
    }

    #[test]
    fn rejects_garbage_and_tampering() {
        assert!(matches!(verify_crx(b"PK\x03\x04", None), Err(ExtError::Format(_))));
        let mut v2 = b"Cr24".to_vec();
        v2.extend_from_slice(&2u32.to_le_bytes());
        v2.extend_from_slice(&0u32.to_le_bytes());
        assert!(matches!(verify_crx(&v2, None), Err(ExtError::Unsupported(_))));
    }

    fn pb(field: u64, data: &[u8]) -> Vec<u8> {
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                let b = (v & 0x7f) as u8;
                v >>= 7;
                if v == 0 {
                    out.push(b);
                    return;
                }
                out.push(b | 0x80);
            }
        }
        let mut out = vec![];
        varint((field << 3) | 2, &mut out);
        varint(data.len() as u64, &mut out);
        out.extend_from_slice(data);
        out
    }

    /// Builds a CRX3 signed by `key`, with `zip` as payload.
    fn make_crx(key: &cng::test_key::Key, zip: &[u8]) -> (Vec<u8>, String) {
        let der = key.public_der();
        let id = id_from_key(&der);
        let raw_id: Vec<u8> = id.as_bytes().chunks(2).map(|c| ((c[0] - b'a') << 4) | (c[1] - b'a')).collect();
        let signed = pb(1, &raw_id);
        let mut msg = b"CRX3 SignedData\x00".to_vec();
        msg.extend_from_slice(&(signed.len() as u32).to_le_bytes());
        msg.extend_from_slice(&signed);
        msg.extend_from_slice(zip);
        let sig = key.sign(&cng::sha256(&msg));
        let mut proof = pb(1, &der);
        proof.extend(pb(2, &sig));
        let mut header = pb(2, &proof);
        header.extend(pb(10000, &signed));
        let mut crx = b"Cr24".to_vec();
        crx.extend_from_slice(&3u32.to_le_bytes());
        crx.extend_from_slice(&(header.len() as u32).to_le_bytes());
        crx.extend(header);
        crx.extend_from_slice(zip);
        (crx, id)
    }

    fn zip_with(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, c) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(c.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn crx3_signature_id_tampering_and_unpack() {
        let key = cng::test_key::Key::new();
        let zip = zip_with(&[
            ("manifest.json", r#"{"manifest_version":3,"name":"Signed","version":"1.0"}"#),
            ("a/b.js", "x"),
        ]);
        let (crx, id) = make_crx(&key, &zip);
        let (v, payload) = verify_crx(&crx, Some(&id)).expect("valid package");
        assert_eq!((v.id.as_str(), v.valid_signatures), (id.as_str(), 1));
        assert!(verify_crx(&crx, None).is_ok());
        // Another id requested (store install of a different extension).
        assert!(matches!(verify_crx(&crx, Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")), Err(ExtError::Signature(_))));
        // One byte of the payload changed.
        let mut bad = crx.clone();
        let last = bad.len() - 5;
        bad[last] ^= 1;
        assert!(matches!(verify_crx(&bad, None), Err(ExtError::Signature(_))));
        // Signed by a different key than the id owner.
        let (other, _) = make_crx(&cng::test_key::Key::new(), &zip);
        let mut mixed = other.clone();
        let hlen = u32::from_le_bytes(crx[8..12].try_into().unwrap()) as usize;
        let ohlen = u32::from_le_bytes(other[8..12].try_into().unwrap()) as usize;
        mixed.truncate(12 + ohlen);
        mixed.extend_from_slice(&crx[12 + hlen..]);
        assert!(verify_crx(&mixed, Some(&id)).is_err());

        let dir = std::env::temp_dir().join(format!("nova-ext-u-{}", std::process::id()));
        unpack(payload, &dir, &v.publisher_key).unwrap();
        let m: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert!(m["key"].as_str().is_some_and(|k| !k.is_empty()), "publisher key written");
        assert!(dir.join("a/b.js").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unpack_rejects_path_traversal() {
        let zip = zip_with(&[("manifest.json", "{}"), ("../evil.txt", "x")]);
        let dir = std::env::temp_dir().join(format!("nova-ext-t-{}", std::process::id()));
        assert!(unpack(&zip, &dir, b"k").is_err());
        assert!(!dir.parent().unwrap().join("evil.txt").exists());
    }

    /// Real store packages downloaded by the Stage 1 PoC are not in the repo; the self-test covers them.
    #[test]
    fn sha256_known_answer() {
        let h = cng::sha256(b"abc");
        assert_eq!(nibbles(&h[..2]), "lkhi"); // 0xba 0x78
        assert_eq!(h[31], 0xad);
    }
}

#[cfg(test)]
mod keygen {
    /// Prints a fresh public key for test fixtures: `cargo test -p nova-extensions print_test_key -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_test_key() {
        use base64::Engine;
        let k = crate::cng::test_key::Key::new();
        let der = k.public_der();
        println!("KEY={}", base64::engine::general_purpose::STANDARD.encode(&der));
        println!("ID={}", crate::id_from_key(&der));
    }
}
