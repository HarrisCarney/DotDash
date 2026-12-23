//! What a release signature is, for the tool that makes them and for Dotdash, which checks them.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

/// Before the file in the signed text. Changing it makes every installed Dotdash refuse new releases.
const PURPOSE: &[u8] = b"Dotdash release 1\0";

/// The signed text holds the version too, so an old release cannot be offered again as a new one.
fn message(version: &str, file: &[u8]) -> Vec<u8> {
    let mut text = Vec::with_capacity(PURPOSE.len() + version.len() + 1 + file.len());
    text.extend_from_slice(PURPOSE);
    text.extend_from_slice(version.as_bytes());
    text.push(0);
    text.extend_from_slice(file);
    text
}

pub fn sign(private: &[u8; 32], version: &str, file: &[u8]) -> [u8; 64] {
    SigningKey::from_bytes(private).sign(&message(version, file)).to_bytes()
}

pub fn verify(public: &[u8; 32], version: &str, file: &[u8], signature: &[u8; 64]) -> bool {
    // A zero byte in the version could move the border between version and file.
    !version.contains('\0')
        && VerifyingKey::from_bytes(public)
            .is_ok_and(|key| key.verify_strict(&message(version, file), &Signature::from_bytes(signature)).is_ok())
}

pub fn public_of(private: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(private).verifying_key().to_bytes()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Exactly `N` bytes in hexadecimal, with space around them ignored.
pub fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_the_file_and_the_version() {
        let private = [7; 32];
        let public = public_of(&private);
        let signature = sign(&private, "1.2.3", b"program");
        assert!(verify(&public, "1.2.3", b"program", &signature));
        assert!(!verify(&public, "1.2.4", b"program", &signature));
        assert!(!verify(&public, "1.2.3", b"programme", &signature));
        assert!(!verify(&public_of(&[8; 32]), "1.2.3", b"program", &signature));
        // Moving text between version and file must not work either.
        assert!(!verify(&public, "1.2.3\0prog", b"ram", &sign(&private, "1.2.3", b"prog\0ram")));
    }

    #[test]
    fn hexadecimal_is_strict() {
        assert_eq!(from_hex::<2>(" 0aFf\r\n"), Some([10, 255]));
        assert_eq!(from_hex::<2>("0aff00"), None);
        assert_eq!(from_hex::<2>("+aff"), None);
        assert_eq!(from_hex::<2>("0añ"), None);
        assert_eq!(from_hex(&to_hex(&[1, 2, 3])), Some([1, 2, 3]));
    }
}
