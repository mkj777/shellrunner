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

#[cfg(test)]
mod tests {
    use super::*;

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
