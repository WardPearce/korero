//! The authenticated direct-message and contact-proof formats in sdk/src/direct-crypto.ts and
//! sdk/src/contact-proof.ts. The server receives ciphertext and never sees attachment names or keys.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::{Signature, VerifyingKey};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{DirectMessage, DirectPacket, DirectPeer};
use crate::identity::{decode_base64url, encode_base64url};
use crate::{Error, Identity, Result};

const PREFIX: &str = "\0korero-rich-message-v1\n";
const ATTACHMENT_CONTEXT: &[u8] = b"korero-direct-attachment-v1";
pub const ATTACHMENT_OVERHEAD: usize = 28;
pub const MAX_ATTACHMENTS: usize = 10;

fn crypto_error(message: &str) -> Error {
    Error::Identity(message.into())
}

fn canonical<const N: usize>(value: &str) -> Option<[u8; N]> {
    if value.len() != (N * 4).div_ceil(3) {
        return None;
    }
    let bytes: [u8; N] = decode_base64url(value).ok()?.try_into().ok()?;
    (encode_base64url(&bytes) == value).then_some(bytes)
}

fn public_key(value: &str) -> Option<VerifyingKey> {
    let bytes = canonical(value)?;
    let point = CompressedEdwardsY(bytes).decompress()?;
    if point.compress().to_bytes() != bytes || point.is_small_order() || !point.is_torsion_free() {
        return None;
    }
    VerifyingKey::from_bytes(&bytes).ok()
}

#[derive(Clone)]
pub struct Conversation {
    server_id: String,
    owner_id: String,
    peer_id: String,
    identity: Identity,
    peer_key: VerifyingKey,
    shared: Hkdf<Sha256>,
    safety_code: String,
}

impl Conversation {
    pub fn new(server_id: &str, owner_id: &str, identity: Identity, peer: &DirectPeer) -> Result<Self> {
        let own_key = identity.public_key();
        if own_key != peer.own_public_key {
            return Err(crypto_error("Reconnect using the identity registered on this server."));
        }
        let invalid = || crypto_error("Invalid conversation identity.");
        if owner_id == peer.account_id || own_key == peer.public_key {
            return Err(invalid());
        }
        let peer_key = public_key(&peer.public_key).ok_or_else(invalid)?;
        let mut participants = [[owner_id, &own_key], [&peer.account_id, &peer.public_key]];
        participants.sort_by_key(|pair| pair[0]);
        let transcript = serde_json::to_vec(&("korero-direct-safety-code-v1", server_id, participants)).unwrap();
        let digest = Sha256::digest(transcript);
        let safety_code = digest[..16].iter().map(|byte| format!("{byte:02x}")).collect();
        let scalar = Zeroizing::new(identity.signing_key().to_scalar_bytes());
        let secret = Zeroizing::new(peer_key.to_montgomery().mul_clamped(*scalar).to_bytes());
        let shared = Hkdf::new(Some(&[0; 32]), &*secret);
        Ok(Self {
            server_id: server_id.into(), owner_id: owner_id.into(), peer_id: peer.account_id.clone(),
            identity, peer_key, shared, safety_code,
        })
    }

    pub fn safety_code(&self) -> &str {
        &self.safety_code
    }

    fn fields<'a>(&'a self, sender: &'a str, recipient: &'a str, id: &'a str) -> [&'a str; 5] {
        ["korero-direct-message-v1", &self.server_id, sender, recipient, id]
    }

    fn cipher(&self, additional_data: &[u8]) -> Aes256Gcm {
        let mut key = Zeroizing::new([0; 32]);
        self.shared.expand(additional_data, &mut *key).expect("AES-256 key fits HKDF output");
        Aes256Gcm::new_from_slice(&*key).expect("AES-256 key length")
    }

    pub fn encrypt(&self, text: &str, id: Option<&str>) -> Result<DirectPacket> {
        let id = id.map(str::to_owned).unwrap_or_else(|| Uuid::new_v4().to_string());
        let fields = self.fields(&self.owner_id, &self.peer_id, &id);
        let aad = serde_json::to_vec(&fields).unwrap();
        let iv = random::<12>();
        let sealed = self.cipher(&aad).encrypt(Nonce::from_slice(&iv), Payload { msg: text.as_bytes(), aad: &aad })
            .map_err(|_| crypto_error("Could not encrypt the message."))?;
        let nonce = encode_base64url(&iv);
        let ciphertext = encode_base64url(&sealed);
        let [domain, server, sender, recipient, message] = fields;
        let signature = self.identity.sign_transcript(&[domain, server, sender, recipient, message, &nonce, &ciphertext])?;
        Ok(DirectPacket { account_id: self.peer_id.clone(), id, nonce, ciphertext, signature })
    }

    pub fn decrypt(&self, message: &DirectMessage) -> Result<String> {
        let reference = &message.reference;
        if reference.peer(&self.owner_id) != Some(&self.peer_id) {
            return Err(crypto_error("The message belongs to a different conversation."));
        }
        let key = if reference.sender_id == self.owner_id { self.identity.signing_key().verifying_key() } else { self.peer_key };
        let invalid = || crypto_error("The message signature could not be verified.");
        let signature = Signature::from_bytes(&canonical(&message.signature).ok_or_else(invalid)?);
        let fields = self.fields(&reference.sender_id, &reference.recipient_id, &reference.id);
        let [domain, server, sender, recipient, id] = fields;
        let signed = serde_json::to_vec(&[domain, server, sender, recipient, id, &message.nonce, &message.ciphertext]).unwrap();
        key.verify_strict(&signed, &signature).map_err(|_| invalid())?;
        let aad = serde_json::to_vec(&fields).unwrap();
        let ciphertext = decode_base64url(&message.ciphertext)?;
        let invalid = || crypto_error("The message could not be decrypted.");
        let nonce = canonical::<12>(&message.nonce).ok_or_else(invalid)?;
        let bytes = self.cipher(&aad).decrypt(Nonce::from_slice(&nonce), Payload { msg: &ciphertext, aad: &aad })
            .map_err(|_| invalid())?;
        String::from_utf8(bytes).map_err(|_| invalid())
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

pub fn contact_nonce() -> String {
    encode_base64url(&random::<32>())
}

#[derive(Clone, Copy)]
pub struct ContactProofContext<'a> {
    pub origin: &'a str,
    pub server_id: &'a str,
    pub requester_id: &'a str,
    pub holder_id: &'a str,
    pub nonce: &'a str,
}

impl ContactProofContext<'_> {
    fn fields<'a>(&'a self, public_key: &'a str) -> [&'a str; 7] {
        ["korero-direct-contact-proof-v1", self.origin, self.server_id, self.requester_id, self.holder_id, public_key, self.nonce]
    }

    pub fn sign(self, identity: &Identity) -> Result<String> {
        if canonical::<32>(self.nonce).is_none() {
            return Err(crypto_error("Invalid contact challenge."));
        }
        identity.sign_transcript(&self.fields(&identity.public_key()))
    }

    pub fn verify(self, key: &str, signature: &str) -> bool {
        let (Some(public_key), Some(signature), Some(_)) =
            (public_key(key), canonical(signature), canonical::<32>(self.nonce))
        else { return false };
        let transcript = serde_json::to_vec(&self.fields(key)).unwrap();
        public_key.verify_strict(&transcript, &Signature::from_bytes(&signature)).is_ok()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DirectAttachment {
    pub name: String,
    pub size: u64,
    pub key: String,
}

fn unsafe_name(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}' | '/' | ':' | '\\')
}

fn valid_attachment(file: &DirectAttachment) -> bool {
    !file.name.is_empty() && file.name.encode_utf16().count() <= 255 && !file.name.contains(unsafe_name)
        && (1..(1u64 << 53)).contains(&file.size) && canonical::<32>(&file.key).is_some()
}

fn valid_sticker(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectContent {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<DirectAttachment>,
}

impl DirectContent {
    pub fn encode(&self) -> Result<String> {
        if self.sticker_id.as_deref().is_some_and(|id| !valid_sticker(id))
            || (self.sticker_id.is_some() && !self.attachments.is_empty())
            || self.attachments.len() > MAX_ATTACHMENTS || !self.attachments.iter().all(valid_attachment)
        {
            return Err(crypto_error("Invalid direct message attachments or sticker."));
        }
        if self.html.as_deref().is_none_or(str::is_empty) && self.sticker_id.is_none() && self.attachments.is_empty() {
            return Ok(self.text.clone());
        }
        let mut value = serde_json::to_value(self).unwrap();
        value["html"] = serde_json::json!(self.html.as_deref().unwrap_or_default());
        Ok(format!("{PREFIX}{value}"))
    }

    pub fn decode(text: String) -> Self {
        if let Some(value) = text.strip_prefix(PREFIX).and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok()) {
            let html = value["html"].as_str().map(str::to_owned);
            let sticker_id = value["stickerId"].as_str().filter(|id| valid_sticker(id)).map(str::to_owned);
            if let Some(text) = value["text"].as_str().filter(|_| html.is_some() || sticker_id.is_some()) {
                let attachments = if sticker_id.is_some() { Vec::new() } else {
                    value["attachments"].as_array().into_iter().flatten().take(MAX_ATTACHMENTS)
                        .filter_map(|file| serde_json::from_value(file.clone()).ok()).filter(valid_attachment).collect()
                };
                return Self { text: text.to_owned(), html, sticker_id, attachments };
            }
        }
        Self { text, html: None, sticker_id: None, attachments: Vec::new() }
    }
}

pub fn encrypt_attachment(name: &str, file: &[u8]) -> Result<(DirectAttachment, Vec<u8>)> {
    if file.is_empty() {
        return Err(crypto_error("An attachment is empty."));
    }
    let mut units = 0;
    let name: String = name.chars().take_while(|c| {
        units += c.len_utf16();
        units <= 255
    }).map(|c| if unsafe_name(c) { '_' } else { c }).collect();
    let name = if name.is_empty() { "file".into() } else { name };
    let key = Zeroizing::new(random::<32>());
    let nonce = random::<12>();
    let mut data = nonce.to_vec();
    let cipher = Aes256Gcm::new_from_slice(&*key).expect("AES-256 key length");
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: file, aad: ATTACHMENT_CONTEXT })
        .map_err(|_| crypto_error("Could not encrypt the attachment."))?;
    data.extend_from_slice(&sealed);
    Ok((DirectAttachment { name, size: file.len() as u64, key: encode_base64url(&*key) }, data))
}

pub fn decrypt_attachment(key: &str, data: &[u8]) -> Result<Vec<u8>> {
    let invalid = || crypto_error("The attachment could not be decrypted.");
    let key = Zeroizing::new(canonical::<32>(key).ok_or_else(invalid)?);
    if data.len() <= ATTACHMENT_OVERHEAD {
        return Err(invalid());
    }
    let cipher = Aes256Gcm::new_from_slice(&*key).expect("AES-256 key length");
    cipher.decrypt(Nonce::from_slice(&data[..12]), Payload { msg: &data[12..], aad: ATTACHMENT_CONTEXT })
        .map_err(|_| invalid())
}
