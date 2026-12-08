//! AEAD seal for the stored refresh token: ChaCha20-Poly1305, key = SHA-256 of the key string
//! (env `CAL_TOKEN_KEY`), random 96-bit nonce per seal, fixed AAD. The key never leaves memory.

use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};

const AAD: &[u8] = b"cal-refresh-v1";

fn key(k: &str) -> LessSafeKey {
    let d = digest::digest(&digest::SHA256, k.as_bytes());
    // A 32-byte key always fits CHACHA20_POLY1305.
    LessSafeKey::new(UnboundKey::new(&aead::CHACHA20_POLY1305, d.as_ref()).expect("32-byte key"))
}

/// Encrypt `plain`; returns `(nonce, ciphertext || tag)`.
pub fn seal(key_str: &str, plain: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut n = [0u8; aead::NONCE_LEN];
    SystemRandom::new()
        .fill(&mut n)
        .expect("system randomness unavailable");
    let mut blob = plain.to_vec();
    key(key_str)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(n), Aad::from(AAD), &mut blob)
        .expect("seal cannot fail for in-memory buffers");
    (n.to_vec(), blob)
}

/// Decrypt; `None` for a wrong key, nonce or a modified blob.
pub fn open(key_str: &str, nonce: &[u8], blob: &[u8]) -> Option<Vec<u8>> {
    let n: [u8; aead::NONCE_LEN] = nonce.try_into().ok()?;
    let mut buf = blob.to_vec();
    let plain = key(key_str)
        .open_in_place(Nonce::assume_unique_for_key(n), Aad::from(AAD), &mut buf)
        .ok()?;
    Some(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let (n, b) = seal("k1", b"refresh-token");
        assert_eq!(n.len(), 12);
        assert!(!b.windows(13).any(|w| w == b"refresh-token"));
        assert_eq!(open("k1", &n, &b).unwrap(), b"refresh-token");
        assert_ne!(seal("k1", b"x").0, seal("k1", b"x").0, "fresh nonce");
    }

    #[test]
    fn wrong_key_fails() {
        let (n, b) = seal("k1", b"tok");
        assert!(open("k2", &n, &b).is_none());
    }

    #[test]
    fn tampering_fails() {
        let (n, mut b) = seal("k1", b"tok");
        b[0] ^= 1;
        assert!(open("k1", &n, &b).is_none());
        let (mut n2, b2) = seal("k1", b"tok");
        n2[0] ^= 1;
        assert!(open("k1", &n2, &b2).is_none());
        assert!(open("k1", &n2[..5], &b2).is_none());
    }
}
