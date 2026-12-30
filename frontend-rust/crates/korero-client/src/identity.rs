//! Ed25519 device identities, compatible with `sdk/src/identity.ts` and `frontend/electron/identity.mjs`.
//!
//! A private key is the base64url encoding of an 83-byte PKCS#8 envelope: a fixed 16-byte header,
//! the 32-byte seed, the tag `81 21 00` and the 32-byte public key. The seed never leaves this
//! process except in an encrypted export.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use rand::RngCore;
use serde::Serialize;

use crate::error::{Error, Result};

const PKCS8_HEADER: [u8; 16] = [0x30, 0x51, 2, 1, 1, 0x30, 5, 6, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20];
const PUBLIC_TAG: [u8; 3] = [0x81, 0x21, 0];
const EXPORT_HEADER: &[u8] = b"KORERO-IDENTITY-1";
const EXPORT_ITERATIONS: u32 = 600_000;

pub fn encode_base64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decodes unpadded base64url, also tolerating padding as `atob` does.
pub fn decode_base64url(value: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(value.trim_end_matches('='))
        .map_err(|_| Error::Identity("Invalid base64url value.".into()))
}

/// A device identity. `Debug` never prints the seed.
#[derive(Clone)]
pub struct Identity {
    signing: SigningKey,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("public_key", &self.public_key()).finish_non_exhaustive()
    }
}

fn invalid_key() -> Error {
    Error::Identity("Invalid Korero.chat identity key.".into())
}

impl Identity {
    pub fn generate() -> Self {
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        Self::from_seed(seed)
    }

    pub fn from_seed(seed: [u8; 32]) -> Self {
        Identity { signing: SigningKey::from_bytes(&seed) }
    }

    fn from_envelope(pkcs8: &[u8]) -> Result<Self> {
        if pkcs8.len() != 83 || pkcs8[..16] != PKCS8_HEADER || pkcs8[48..51] != PUBLIC_TAG {
            return Err(invalid_key());
        }
        let seed: [u8; 32] = pkcs8[16..48].try_into().unwrap();
        let identity = Self::from_seed(seed);
        if identity.signing.verifying_key().as_bytes() != &pkcs8[51..] {
            return Err(invalid_key());
        }
        Ok(identity)
    }

    /// Loads the 111-character private key string used by the other clients.
    pub fn from_private_key(private_key: &str) -> Result<Self> {
        let trimmed = private_key.trim();
        if trimmed.len() != 111 {
            return Err(invalid_key());
        }
        Self::from_envelope(&decode_base64url(trimmed).map_err(|_| invalid_key())?)
    }

    fn envelope(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(83);
        out.extend_from_slice(&PKCS8_HEADER);
        out.extend_from_slice(self.signing.as_bytes());
        out.extend_from_slice(&PUBLIC_TAG);
        out.extend_from_slice(self.signing.verifying_key().as_bytes());
        out
    }

    /// The private key in the shared string format. Treat the result as a secret.
    pub fn private_key(&self) -> String {
        encode_base64url(&self.envelope())
    }

    /// The raw 32-byte public key as unpadded base64url.
    pub fn public_key(&self) -> String {
        encode_base64url(self.signing.verifying_key().as_bytes())
    }

    pub(crate) fn signing_key(&self) -> &SigningKey {
        &self.signing
    }

    /// Signs the compact JSON of `transcript`, as `JSON.stringify` would produce it.
    pub fn sign_transcript<T: Serialize + ?Sized>(&self, transcript: &T) -> Result<String> {
        let bytes = serde_json::to_vec(transcript).map_err(|e| Error::Protocol(e.to_string()))?;
        Ok(encode_base64url(&self.signing.sign(&bytes).to_bytes()))
    }

    /// Encrypts the identity with a passphrase, in the `KORERO-IDENTITY-1` export format.
    pub fn export(&self, passphrase: &str) -> Result<String> {
        let mut salt = [0u8; 16];
        let mut iv = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut salt);
        rand::rngs::OsRng.fill_bytes(&mut iv);
        let cipher = wrapping_key(passphrase, &salt)?;
        let sealed = cipher
            .encrypt(Nonce::from_slice(&iv), Payload { msg: &self.envelope(), aad: EXPORT_HEADER })
            .map_err(|_| Error::Identity("Could not encrypt the identity.".into()))?;
        let mut out = Vec::with_capacity(EXPORT_HEADER.len() + 16 + 12 + sealed.len());
        out.extend_from_slice(EXPORT_HEADER);
        out.extend_from_slice(&salt);
        out.extend_from_slice(&iv);
        out.extend_from_slice(&sealed);
        Ok(encode_base64url(&out))
    }

    /// Decrypts an identity export made by any Korero client.
    pub fn import(blob: &str, passphrase: &str) -> Result<Self> {
        let damaged = || Error::Identity("Invalid Korero.chat identity export.".into());
        if blob.len() > 1024 {
            return Err(damaged());
        }
        let bytes = decode_base64url(blob.trim()).map_err(|_| damaged())?;
        let offset = EXPORT_HEADER.len();
        if bytes.len() != offset + 16 + 12 + 83 + 16 || &bytes[..offset] != EXPORT_HEADER {
            return Err(damaged());
        }
        let cipher = wrapping_key(passphrase, &bytes[offset..offset + 16])?;
        let pkcs8 = cipher
            .decrypt(Nonce::from_slice(&bytes[offset + 16..offset + 28]), Payload { msg: &bytes[offset + 28..], aad: EXPORT_HEADER })
            .map_err(|_| Error::Identity("Incorrect passphrase or damaged identity export.".into()))?;
        Self::from_envelope(&pkcs8)
    }
}

fn wrapping_key(passphrase: &str, salt: &[u8]) -> Result<Aes256Gcm> {
    if passphrase.chars().count() < 12 {
        return Err(Error::Identity("Use a passphrase of at least 12 characters.".into()));
    }
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(passphrase.as_bytes(), salt, EXPORT_ITERATIONS, &mut key);
    Ok(Aes256Gcm::new_from_slice(&key).expect("32-byte key"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn vectors() -> Value {
        serde_json::from_str(include_str!("../tests/vectors/identity.json")).unwrap()
    }

    #[test]
    fn matches_typescript_key_format() {
        let v = vectors();
        let seed: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&v["seedHex"].as_str().unwrap()[i * 2..i * 2 + 2], 16).unwrap()).collect();
        let identity = Identity::from_seed(seed.try_into().unwrap());
        assert_eq!(identity.private_key(), v["privateKey"].as_str().unwrap());
        assert_eq!(identity.public_key(), v["publicKey"].as_str().unwrap());
        let loaded = Identity::from_private_key(v["privateKey"].as_str().unwrap()).unwrap();
        assert_eq!(loaded.public_key(), identity.public_key());
    }

    #[test]
    fn transcript_bytes_and_signature_match_typescript() {
        let v = vectors();
        let identity = Identity::from_private_key(v["privateKey"].as_str().unwrap()).unwrap();
        let transcript = &v["transcript"];
        assert_eq!(serde_json::to_string(transcript).unwrap(), v["transcriptJson"].as_str().unwrap());
        // Built the way the auth flow builds it, from typed values.
        let typed = (
            "korero-identity-v1",
            "1a2b3c4d-0000-4000-8000-000000000001",
            "https://127.0.0.1:8443",
            "login",
            "challenge-id_123",
            identity.public_key(),
            "",
            "Wār's \"desktop\" ✓",
            1767225600123i64,
        );
        assert_eq!(serde_json::to_string(&typed).unwrap(), v["transcriptJson"].as_str().unwrap());
        assert_eq!(identity.sign_transcript(&typed).unwrap(), v["signature"].as_str().unwrap());
    }

    #[test]
    fn imports_typescript_export_and_round_trips() {
        let v = vectors();
        let passphrase = v["passphrase"].as_str().unwrap();
        let imported = Identity::import(v["exported"].as_str().unwrap(), passphrase).unwrap();
        assert_eq!(imported.private_key(), v["privateKey"].as_str().unwrap());
        assert!(Identity::import(v["exported"].as_str().unwrap(), "wrong passphrase!!").is_err());
        let blob = imported.export(passphrase).unwrap();
        assert_eq!(Identity::import(&blob, passphrase).unwrap().public_key(), imported.public_key());
        assert!(imported.export("short").is_err());
    }

    #[test]
    fn rejects_tampered_keys() {
        let v = vectors();
        let mut key = v["privateKey"].as_str().unwrap().to_owned();
        key.replace_range(110..111, if key.ends_with('A') { "B" } else { "A" });
        assert!(Identity::from_private_key(&key).is_err());
        assert!(Identity::from_private_key("short").is_err());
    }

    #[test]
    fn debug_hides_seed() {
        let identity = Identity::generate();
        let text = format!("{identity:?}");
        assert!(!text.contains(&identity.private_key()));
    }
}
