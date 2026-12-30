//! Encrypted device links shared with frontend/src/lib/identity/device-link.ts.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::hosted::{random, seal, unseal, AccountPreferences, Bookmark, BookmarkPassword, HostedAccount};
use crate::identity::{decode_base64url, encode_base64url};
use crate::{Error, Identity, Result};

pub const PREFIX: &str = "KORERO-LINK-1.";
pub const MAX_PAYLOAD_LENGTH: usize = 2200;
const ADDITIONAL_DATA: &[u8] = b"korero-device-link-v1";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const ITERATIONS: u32 = 600_000;

pub struct DeviceLink {
    pub payload: String,
    pub code: String,
}

pub enum LinkedIdentity {
    Local { identity: Identity, username: String, preferences: AccountPreferences },
    Hosted(HostedAccount),
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum LinkData {
    Local {
        username: String,
        #[serde(rename = "privateKey")]
        private_key: String,
        servers: Vec<Bookmark>,
        #[serde(default)]
        passwords: Vec<BookmarkPassword>,
    },
    Hosted(HostedAccount),
}

#[derive(Serialize, Deserialize)]
struct VersionedLink {
    v: u8,
    #[serde(flatten)]
    data: LinkData,
}

impl DeviceLink {
    pub fn local(username: String, identity: &Identity, preferences: AccountPreferences) -> Result<Self> {
        create(LinkData::Local {
            username, private_key: identity.private_key(), servers: preferences.servers,
            passwords: preferences.server_passwords.unwrap_or_default(),
        })
    }

    pub fn hosted(account: HostedAccount) -> Result<Self> {
        create(LinkData::Hosted(account))
    }
}

fn create(data: LinkData) -> Result<DeviceLink> {
    let code: String = random::<16>().into_iter().map(|byte| ALPHABET[(byte & 31) as usize] as char).collect();
    let salt = random::<16>();
    let plain = Zeroizing::new(serde_json::to_vec(&VersionedLink { v: 1, data })
        .map_err(|_| Error::Identity("Could not prepare the device link.".into()))?);
    let mut bytes = salt.to_vec();
    bytes.extend(seal(&link_key(&code, &salt), &plain, ADDITIONAL_DATA)?);
    let payload = format!("{PREFIX}{}", encode_base64url(&bytes));
    if payload.len() > MAX_PAYLOAD_LENGTH {
        return Err(Error::Identity("This identity has too many saved servers or passwords to link by QR code.".into()));
    }
    let code = code.as_bytes().chunks(4).map(|part| std::str::from_utf8(part).expect("ASCII link code"))
        .collect::<Vec<_>>().join("-");
    Ok(DeviceLink { payload, code })
}

pub fn open(payload: &str, code: &str) -> Result<LinkedIdentity> {
    let payload = payload.trim();
    let invalid = || Error::Identity("Scan a Korero.chat device link.".into());
    let body = payload.strip_prefix(PREFIX).filter(|_| payload.len() <= MAX_PAYLOAD_LENGTH).ok_or_else(invalid)?;
    let bytes = decode_base64url(body).map_err(|_| invalid())?;
    if bytes.len() <= 16 + 12 + 16 {
        return Err(invalid());
    }
    let (salt, ciphertext) = bytes.split_at(16);
    let code = normalize(code)?;
    let plain = Zeroizing::new(unseal(&link_key(&code, salt), ciphertext, ADDITIONAL_DATA)
        .map_err(|_| Error::Identity("Incorrect link code or damaged device link.".into()))?);
    let damaged = || Error::Identity("The device link is damaged.".into());
    let VersionedLink { v: 1, data } = serde_json::from_slice(&plain).map_err(|_| damaged())? else {
        return Err(damaged());
    };
    match data {
        LinkData::Hosted(account) => Ok(LinkedIdentity::Hosted(account)),
        LinkData::Local { username, private_key, servers, passwords } => {
            let private_key = Zeroizing::new(private_key);
            let identity = Identity::from_private_key(&private_key).map_err(|_| damaged())?;
            let mut preferences = AccountPreferences { servers, server_passwords: Some(passwords), appearance: None };
            preferences.validate().map_err(|_| damaged())?;
            Ok(LinkedIdentity::Local { identity, username, preferences })
        }
    }
}

fn normalize(code: &str) -> Result<String> {
    let normalized: String = code.chars().filter(|ch| !ch.is_whitespace() && *ch != '-')
        .map(|ch| match ch.to_ascii_uppercase() { 'O' => '0', 'I' | 'L' => '1', other => other }).collect();
    if normalized.len() != 16 || !normalized.bytes().all(|byte| ALPHABET.contains(&byte)) {
        return Err(Error::Identity("Enter the 16-character link code shown on the other device.".into()));
    }
    Ok(normalized)
}

fn link_key(code: &str, salt: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0; 32]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(code.as_bytes(), salt, ITERATIONS, key.as_mut());
    key
}
