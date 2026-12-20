//! Keys and hashes. A key is never stored or logged on the server: only its SHA-256.

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Characters of a key: letters and digits, easy to copy, no look-alike problems for a file.
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
pub const KEY_LEN: usize = 32;

/// A fresh random key of `KEY_LEN` characters (62^32, about 190 bits).
pub fn new_key() -> Result<String, String> {
    let mut out = String::with_capacity(KEY_LEN);
    while out.len() < KEY_LEN {
        let mut buf = [0u8; 64];
        getrandom::fill(&mut buf).map_err(|e| format!("no randomness: {e}"))?;
        // Rejection sampling: 248 = 4 * 62, so every character is equally likely.
        for b in buf {
            if b < 248 && out.len() < KEY_LEN {
                out.push(char::from(ALPHABET[usize::from(b) % ALPHABET.len()]));
            }
        }
    }
    Ok(out)
}

/// 32 random bytes (the client's device secret).
pub fn random_bytes() -> Result<[u8; 32], String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| format!("no randomness: {e}"))?;
    Ok(buf)
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(sha256(data))
}

/// Whether two hashes (hex text) are equal, in time that doesn't depend on where they differ.
pub fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

/// A key as a client may send it: `KEY_LEN` characters of the alphabet.
pub fn valid_key(key: &str) -> bool {
    key.len() == KEY_LEN && key.bytes().all(|b| ALPHABET.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_valid_and_differ() {
        let a = new_key().unwrap();
        let b = new_key().unwrap();
        assert!(valid_key(&a) && valid_key(&b));
        assert_ne!(a, b);
    }

    #[test]
    fn compare() {
        let h = sha256_hex(b"abc");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(ct_eq(&h, &sha256_hex(b"abc")));
        assert!(!ct_eq(&h, &sha256_hex(b"abd")));
        assert!(!ct_eq(&h, "ba78"));
    }
}
