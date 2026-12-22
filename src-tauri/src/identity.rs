//! A device's key pair, by which the others of its group know it.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn bytes<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

fn signing(secret: &str) -> Option<SigningKey> {
    Some(SigningKey::from_bytes(&bytes::<32>(secret)?))
}

/// A new private key; it never leaves the device.
pub fn secret() -> Result<String, String> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    Ok(hex(&seed))
}

/// The public key of a private one.
pub fn key(secret: &str) -> Option<String> {
    Some(hex(signing(secret)?.verifying_key().as_bytes()))
}

/// The member id that belongs to a public key.
pub fn id(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes())[..8])
}

pub fn sign(secret: &str, message: &str) -> Option<String> {
    Some(hex(&signing(secret)?.sign(message.as_bytes()).to_bytes()))
}

pub fn verify(key: &str, message: &str, signature: &str) -> bool {
    let key = bytes::<32>(key).and_then(|k| VerifyingKey::from_bytes(&k).ok());
    let signature = bytes::<64>(signature).map(|s| Signature::from_bytes(&s));
    key.zip(signature)
        .is_some_and(|(k, s)| k.verify(message.as_bytes(), &s).is_ok())
}

/// What a member signs about itself.
pub fn entry(id: &str, kind: &str, key: &str, rev: u64, address: &str, name: &str) -> String {
    format!("shellrunner-member\n{id}\n{kind}\n{key}\n{rev}\n{address}\n{name}")
}

/// What a member signs to be let in by `server`.
pub fn greeting(server: &str, id: &str, nonce: &str) -> String {
    format!("shellrunner-hello\n{server}\n{id}\n{nonce}")
}

/// The name of a computer in at most `max` characters, with `…` at its end if it was cut.
pub fn short_name(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        return name.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let kept: String = name.chars().take(max - 1).collect();
    format!("{kept}…")
}

/// An id in groups of four characters, to compare it by eye. Ids of older versions may have any length.
pub fn grouped(id: &str) -> String {
    let mut out = String::new();
    for (i, c) in id.chars().enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_and_id_the_phone_derives_too() {
        let key = key(&"01".repeat(32)).unwrap();
        assert_eq!(
            key,
            "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c"
        );
        assert_eq!(id(&key), "95bbfbb1f0ef8f23");
    }

    #[test]
    fn a_short_name_counts_characters_including_the_ellipsis() {
        assert_eq!(short_name("Büro", 4), "Büro");
        assert_eq!(short_name("Büro", 2), "B…");
        assert_eq!(short_name("workstation", 5), "work…");
        assert_eq!(short_name("workstation", 1), "…");
        assert_eq!(short_name("workstation", 0), "");
    }

    #[test]
    fn an_id_is_grouped_by_four() {
        let id = id(&key(&"07".repeat(32)).unwrap());
        assert_eq!(grouped(&id), "27a1 8c41 42f4 1422");
    }

    #[test]
    fn an_id_of_any_length_is_grouped() {
        assert_eq!(grouped(""), "");
        assert_eq!(grouped("abc"), "abc");
        assert_eq!(grouped("abcde"), "abcd e");
        assert_eq!(grouped("abcäe"), "abcä e");
    }

    #[test]
    fn only_the_own_key_signs_for_a_device() {
        let (mine, other) = (secret().unwrap(), secret().unwrap());
        let signed = sign(&mine, "hello").unwrap();
        assert!(verify(&key(&mine).unwrap(), "hello", &signed));
        assert!(!verify(&key(&mine).unwrap(), "hallo", &signed));
        assert!(!verify(&key(&other).unwrap(), "hello", &signed));
        assert!(!verify("nonsense", "hello", &signed));
    }
}
