//! SHA-256 and RSA PKCS#1 v1.5 signature checks with Windows CNG (D-022): no Rust RSA crate.

use windows::Win32::Security::Cryptography::{
    BCryptDestroyKey, BCryptHash, BCryptVerifySignature, CryptDecodeObjectEx, CryptImportPublicKeyInfoEx2,
    BCRYPT_KEY_HANDLE, BCRYPT_PAD_PKCS1, BCRYPT_PKCS1_PADDING_INFO, BCRYPT_SHA256_ALGORITHM, BCRYPT_SHA256_ALG_HANDLE,
    CERT_PUBLIC_KEY_INFO, CRYPT_IMPORT_PUBLIC_KEY_FLAGS, X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO,
};

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    // SAFETY: the pseudo-handle is valid on Windows 10+; input and output are valid slices.
    let st = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    assert!(st.is_ok(), "BCryptHash failed: {st:?}");
    out
}

/// Verifies an RSA PKCS#1 v1.5 SHA-256 signature. `public_key` is a DER SubjectPublicKeyInfo.
pub fn rsa_sha256_verify(public_key: &[u8], digest: &[u8; 32], signature: &[u8]) -> bool {
    // SAFETY: CryptoAPI decode into a buffer of the size it asked for; the key handle is destroyed below.
    unsafe {
        let mut len = 0u32;
        let ty = X509_PUBLIC_KEY_INFO;
        if CryptDecodeObjectEx(X509_ASN_ENCODING, ty, public_key, 0, None, None, &mut len).is_err() || len == 0 {
            return false;
        }
        // u64 backing keeps the structure aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let ptr = buf.as_mut_ptr().cast::<core::ffi::c_void>();
        if CryptDecodeObjectEx(X509_ASN_ENCODING, ty, public_key, 0, None, Some(ptr), &mut len).is_err() {
            return false;
        }
        let info = ptr.cast::<CERT_PUBLIC_KEY_INFO>();
        let mut key = BCRYPT_KEY_HANDLE::default();
        if CryptImportPublicKeyInfoEx2(X509_ASN_ENCODING, info, CRYPT_IMPORT_PUBLIC_KEY_FLAGS(0), None, &mut key)
            .is_err()
        {
            return false;
        }
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let st = BCryptVerifySignature(key, Some(std::ptr::from_ref(&pad).cast()), digest, signature, BCRYPT_PAD_PKCS1);
        let _ = BCryptDestroyKey(key);
        st.is_ok()
    }
}

/// Test-only signing: a fresh RSA-2048 key, its DER public key, and a signer.
#[cfg(test)]
pub(crate) mod test_key {
    use super::*;
    use windows::Win32::Security::Cryptography::{
        szOID_RSA_RSA, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash, CryptEncodeObjectEx,
        CryptExportPublicKeyInfoFromBCryptKeyHandle, BCRYPT_RSA_ALG_HANDLE, CRYPT_ENCODE_OBJECT_FLAGS,
    };

    pub struct Key(BCRYPT_KEY_HANDLE);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: handle created by BCryptGenerateKeyPair.
            unsafe {
                let _ = BCryptDestroyKey(self.0);
            }
        }
    }

    impl Key {
        pub fn new() -> Key {
            // SAFETY: CNG key generation with out-pointers to locals.
            unsafe {
                let mut k = BCRYPT_KEY_HANDLE::default();
                assert!(BCryptGenerateKeyPair(BCRYPT_RSA_ALG_HANDLE, &mut k, 2048, 0).is_ok());
                assert!(BCryptFinalizeKeyPair(k, 0).is_ok());
                Key(k)
            }
        }

        pub fn public_der(&self) -> Vec<u8> {
            // SAFETY: two-call size pattern into aligned buffers.
            unsafe {
                let mut len = 0u32;
                let _ = CryptExportPublicKeyInfoFromBCryptKeyHandle(
                    self.0,
                    X509_ASN_ENCODING,
                    szOID_RSA_RSA,
                    0,
                    None,
                    None,
                    &mut len,
                );
                let mut buf = vec![0u64; (len as usize).div_ceil(8)];
                let info = buf.as_mut_ptr().cast::<CERT_PUBLIC_KEY_INFO>();
                assert!(CryptExportPublicKeyInfoFromBCryptKeyHandle(
                    self.0,
                    X509_ASN_ENCODING,
                    szOID_RSA_RSA,
                    0,
                    None,
                    Some(info),
                    &mut len
                )
                .as_bool());
                let ty = X509_PUBLIC_KEY_INFO;
                let mut n = 0u32;
                CryptEncodeObjectEx(
                    X509_ASN_ENCODING,
                    ty,
                    info.cast(),
                    CRYPT_ENCODE_OBJECT_FLAGS(0),
                    None,
                    None,
                    &mut n,
                )
                .unwrap();
                let mut der = vec![0u8; n as usize];
                CryptEncodeObjectEx(
                    X509_ASN_ENCODING,
                    ty,
                    info.cast(),
                    CRYPT_ENCODE_OBJECT_FLAGS(0),
                    None,
                    Some(der.as_mut_ptr().cast()),
                    &mut n,
                )
                .unwrap();
                der.truncate(n as usize);
                der
            }
        }

        pub fn sign(&self, digest: &[u8; 32]) -> Vec<u8> {
            // SAFETY: two-call size pattern.
            unsafe {
                let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
                let p = Some(std::ptr::from_ref(&pad).cast());
                let mut len = 0u32;
                assert!(BCryptSignHash(self.0, p, digest, None, &mut len, BCRYPT_PAD_PKCS1).is_ok());
                let mut sig = vec![0u8; len as usize];
                assert!(BCryptSignHash(self.0, p, digest, Some(&mut sig), &mut len, BCRYPT_PAD_PKCS1).is_ok());
                sig
            }
        }
    }
}
