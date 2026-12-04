//! Cryptographic primitives of the vault (SECURITY.md §3, D-020). Nothing here touches disk.
//!
//! - KEK = Argon2id(master password, 16-byte salt, params) — 32 bytes.
//! - Sealed blob = 12-byte random nonce || AES-256-GCM ciphertext+tag, with caller-chosen associated data.
//! - Recovery key = 32 random bytes shown as Crockford base32 in groups of four.

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::{Result, VaultError};

pub type Key32 = Zeroizing<[u8; 32]>;

pub const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Argon2id cost. Stored with the vault so it can be raised later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory in KiB.
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// SECURITY.md §3.1: 64 MiB, 3 passes, 4 lanes.
    pub const DEFAULT: Self = Self { m_kib: 64 * 1024, t: 3, p: 4 };
    /// Unit tests only: fast but still Argon2id.
    pub const TEST: Self = Self { m_kib: 64, t: 1, p: 1 };
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the OS random generator is unavailable");
    b
}

pub fn random_key() -> Key32 {
    Zeroizing::new(random::<32>())
}

pub fn derive_kek(password: &[u8], salt: &[u8], p: KdfParams) -> Result<Key32> {
    let params = Params::new(p.m_kib, p.t, p.p, Some(32)).map_err(|e| VaultError::Crypto(e.to_string()))?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, out.as_mut())
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    Ok(out)
}

fn cipher(key: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key))
}

/// Encrypts with a fresh random nonce; returns nonce || ciphertext.
pub fn seal(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let nonce = Nonce::generate();
    let ct = cipher(key).encrypt(&nonce, Payload { msg: plaintext, aad }).expect("AES-GCM encryption cannot fail");
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(nonce.as_slice());
    out.extend(ct);
    out
}

/// Decrypts a blob from [`seal`]. A wrong key, wrong associated data or any modified byte fails.
pub fn open(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if blob.len() < NONCE_LEN + TAG_LEN {
        return Err(VaultError::Corrupt);
    }
    let (n, ct) = blob.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = n.try_into().map_err(|_| VaultError::Corrupt)?;
    cipher(key)
        .decrypt(&Nonce::from(nonce), Payload { msg: ct, aad })
        .map(Zeroizing::new)
        .map_err(|_| VaultError::DecryptFailed)
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Formats 32 bytes as 52 Crockford base32 characters in groups of four (XXXX-XXXX-...).
pub fn recovery_to_string(key: &[u8; 32]) -> Zeroizing<String> {
    let mut chars = Zeroizing::new(String::with_capacity(64));
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut n = 0;
    let mut push = |c: u8, chars: &mut String| {
        if n > 0 && n % 4 == 0 {
            chars.push('-');
        }
        chars.push(c as char);
        n += 1;
    };
    for &b in key {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            push(CROCKFORD[((acc >> bits) & 31) as usize], &mut chars);
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        push(CROCKFORD[((acc << (5 - bits)) & 31) as usize], &mut chars);
    }
    chars
}

/// Parses a recovery key typed by a person: case, spaces and dashes ignored; O→0, I/L→1 (Crockford).
pub fn recovery_from_str(s: &str) -> Result<Key32> {
    let mut out = Zeroizing::new([0u8; 32]);
    let (mut acc, mut bits, mut i) = (0u32, 0u32, 0usize);
    for c in s.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = CROCKFORD.iter().position(|&x| x as char == c).ok_or(VaultError::BadRecoveryKey)? as u32;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            if i >= 32 {
                return Err(VaultError::BadRecoveryKey);
            }
            out[i] = (acc >> bits) as u8;
            i += 1;
            acc &= (1 << bits) - 1;
        }
    }
    if i != 32 {
        return Err(VaultError::BadRecoveryKey);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// RFC 9106 §5.3 Argon2id test vector (secret and associated data set, as the RFC specifies). Checks the
    /// library our KDF calls; `derive_kek` passes our parameters straight through to it.
    #[test]
    fn argon2id_rfc9106_vector() {
        use argon2::{AssociatedData, ParamsBuilder};
        let params = ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .data(AssociatedData::new(&[4u8; 12]).unwrap())
            .output_len(32)
            .build()
            .unwrap();
        let mut out = [0u8; 32];
        Argon2::new_with_secret(&[3u8; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[1u8; 32], &[2u8; 16], &mut out)
            .unwrap();
        assert_eq!(out.as_slice(), hex("0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659").as_slice());
    }

    /// NIST GCM test case 16 (AES-256, 96-bit IV, AAD): checks our cipher wiring against a published vector.
    #[test]
    fn aes256gcm_nist_vector() {
        let key: [u8; 32] = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308").try_into().unwrap();
        let iv: [u8; 12] = hex("cafebabefacedbaddecaf888").try_into().unwrap();
        let pt = hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
        let aad = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let expected = hex("522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662\
                            76fc6ece0f4e1768cddf8853bb2d551b");
        let mut blob = iv.to_vec();
        blob.extend(&expected);
        assert_eq!(open(&key, &aad, &blob).unwrap().as_slice(), pt.as_slice());
    }

    #[test]
    fn seal_open_roundtrip_and_tamper() {
        let k = random_key();
        let blob = seal(&k, b"aad", b"hunter2");
        assert_eq!(open(&k, b"aad", &blob).unwrap().as_slice(), b"hunter2");
        assert_ne!(seal(&k, b"aad", b"hunter2"), blob, "fresh nonce every time");
        assert!(matches!(open(&k, b"other", &blob), Err(VaultError::DecryptFailed)), "aad is bound");
        assert!(matches!(open(&random_key(), b"aad", &blob), Err(VaultError::DecryptFailed)), "wrong key");
        for i in 0..blob.len() {
            let mut t = blob.clone();
            t[i] ^= 1;
            assert!(open(&k, b"aad", &t).is_err(), "byte {i}");
        }
        assert!(matches!(open(&k, b"aad", &blob[..20]), Err(VaultError::Corrupt)));
    }

    #[test]
    fn kdf_depends_on_password_salt_params() {
        let a = derive_kek(b"pw", b"saltsaltsaltsalt", KdfParams::TEST).unwrap();
        assert_eq!(a, derive_kek(b"pw", b"saltsaltsaltsalt", KdfParams::TEST).unwrap());
        assert_ne!(a, derive_kek(b"pw2", b"saltsaltsaltsalt", KdfParams::TEST).unwrap());
        assert_ne!(a, derive_kek(b"pw", b"saltsaltsaltsal2", KdfParams::TEST).unwrap());
        assert_ne!(a, derive_kek(b"pw", b"saltsaltsaltsalt", KdfParams { t: 2, ..KdfParams::TEST }).unwrap());
    }

    #[test]
    fn recovery_key_text_roundtrip() {
        for _ in 0..50 {
            let k = random_key();
            let s = recovery_to_string(&k);
            assert_eq!(s.len(), 52 + 12, "52 characters in 13 groups");
            assert_eq!(recovery_from_str(&s).unwrap(), k);
            let sloppy = s.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
            assert_eq!(recovery_from_str(&sloppy).unwrap(), k, "typed by a person");
        }
        assert!(recovery_from_str("ABCD").is_err());
        assert!(recovery_from_str(&"U".repeat(52)).is_err(), "U is not Crockford");
    }
}
