//! "Install from store" experiment: download a CRX3 from Google's update service,
//! verify its signature and that it really is the requested extension ID, then unpack it.

use std::io::{Cursor, Read};
use std::path::Path;

use rsa::{pkcs8::DecodePublicKey, Pkcs1v15Sign, RsaPublicKey};
use sha2::{Digest, Sha256};

const MAX_CRX: u64 = 64 * 1024 * 1024;

pub fn store_url(id: &str) -> String {
    format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=158.0&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    )
}

pub fn download(id: &str) -> Result<Vec<u8>, String> {
    let resp = ureq::get(&store_url(id)).call().map_err(|e| e.to_string())?;
    let mut buf = vec![];
    resp.into_reader().take(MAX_CRX).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// Minimal protobuf reader for length-delimited fields.
fn fields(mut b: &[u8]) -> Result<Vec<(u64, &[u8])>, String> {
    fn varint(b: &mut &[u8]) -> Result<u64, String> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = b.split_first().ok_or("truncated varint")?;
            *b = rest;
            v |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("varint too long".into())
    }
    let mut out = vec![];
    while !b.is_empty() {
        let key = varint(&mut b)?;
        let (field, wire) = (key >> 3, key & 7);
        match wire {
            2 => {
                let len = varint(&mut b)? as usize;
                if len > b.len() {
                    return Err("truncated field".into());
                }
                out.push((field, &b[..len]));
                b = &b[len..];
            }
            0 => {
                varint(&mut b)?;
            }
            _ => return Err(format!("unsupported wire type {wire}")),
        }
    }
    Ok(out)
}

pub fn id_from_key(pubkey: &[u8]) -> String {
    Sha256::digest(pubkey)[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 0xf])
        .map(|n| (b'a' + n) as char)
        .collect()
}

#[derive(Debug, serde::Serialize)]
pub struct Verified {
    pub id: String,
    #[serde(skip)]
    pub publisher_key: Vec<u8>,
    pub rsa_proofs: usize,
    pub valid_rsa_signatures: usize,
    pub ecdsa_proofs: usize,
    pub zip_bytes: usize,
}

/// Verifies CRX3: the key whose hash equals the declared crx_id must have a valid
/// RSA-SHA256 signature over ("CRX3 SignedData\0" || len || signed_header_data || zip).
pub fn verify<'a>(crx: &'a [u8], expected_id: &str) -> Result<(Verified, &'a [u8]), String> {
    if crx.len() < 12 || &crx[..4] != b"Cr24" {
        return Err("not a CRX file".into());
    }
    let version = u32::from_le_bytes(crx[4..8].try_into().unwrap());
    if version != 3 {
        return Err(format!("unsupported CRX version {version}"));
    }
    let hlen = u32::from_le_bytes(crx[8..12].try_into().unwrap()) as usize;
    let header = crx.get(12..12 + hlen).ok_or("truncated header")?;
    let zip = &crx[12 + hlen..];

    let mut rsa_proofs = vec![];
    let mut ecdsa = 0;
    let mut signed_data: &[u8] = &[];
    for (f, v) in fields(header)? {
        match f {
            2 => rsa_proofs.push(v),
            3 => ecdsa += 1,
            10000 => signed_data = v,
            _ => {}
        }
    }
    let crx_id = fields(signed_data)?
        .into_iter()
        .find(|(f, _)| *f == 1)
        .map(|(_, v)| v)
        .ok_or("signed header has no crx_id")?;
    let crx_id_str: String = crx_id.iter().flat_map(|b| [b >> 4, b & 0xf]).map(|n| (b'a' + n) as char).collect();
    if crx_id_str != expected_id {
        return Err(format!("crx_id {crx_id_str} != requested {expected_id}"));
    }

    let mut msg = Vec::with_capacity(32 + signed_data.len() + zip.len());
    msg.extend_from_slice(b"CRX3 SignedData\x00");
    msg.extend_from_slice(&(signed_data.len() as u32).to_le_bytes());
    msg.extend_from_slice(signed_data);
    msg.extend_from_slice(zip);
    let digest = Sha256::digest(&msg);

    let mut valid = 0;
    let mut id_key_valid = false;
    let mut publisher_key = vec![];
    for proof in &rsa_proofs {
        let pf = fields(proof)?;
        let key = pf.iter().find(|(f, _)| *f == 1).map(|x| x.1).ok_or("proof without key")?;
        let sig = pf.iter().find(|(f, _)| *f == 2).map(|x| x.1).ok_or("proof without signature")?;
        let pk = RsaPublicKey::from_public_key_der(key).map_err(|e| e.to_string())?;
        if pk.verify(Pkcs1v15Sign::new::<Sha256>(), &digest, sig).is_ok() {
            valid += 1;
            if id_from_key(key) == expected_id {
                id_key_valid = true;
                publisher_key = key.to_vec();
            }
        }
    }
    if !id_key_valid {
        return Err("no valid signature from the key that owns this extension ID".into());
    }
    Ok((
        Verified { id: crx_id_str, publisher_key, rsa_proofs: rsa_proofs.len(), valid_rsa_signatures: valid, ecdsa_proofs: ecdsa, zip_bytes: zip.len() },
        zip,
    ))
}

/// Unpacks the zip payload. `ZipArchive::extract` rejects paths escaping `dest`.
/// Also writes the publisher key into manifest.json ("key"): that is what gives an unpacked
/// extension the same ID as in the store (otherwise the ID is derived from the folder path).
pub fn unpack(zip: &[u8], dest: &Path, publisher_key: &[u8]) -> Result<(), String> {
    if dest.exists() {
        std::fs::remove_dir_all(dest).map_err(|e| e.to_string())?;
    }
    let mut ar = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
    ar.extract(dest).map_err(|e| e.to_string())?;
    // Chrome strips this before loading; a leftover _metadata dir can break unpacked loading.
    let _ = std::fs::remove_dir_all(dest.join("_metadata"));
    use base64::Engine;
    let mpath = dest.join("manifest.json");
    let raw = std::fs::read_to_string(&mpath).map_err(|e| e.to_string())?;
    let mut m: serde_json::Value =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    m["key"] = serde_json::Value::String(base64::engine::general_purpose::STANDARD.encode(publisher_key));
    std::fs::write(&mpath, serde_json::to_string_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
    Ok(())
}
