//! The encrypted account provider protocol shared with frontend/src/lib/identity/hosted-account.ts.

use std::collections::HashSet;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use url::Url;
use zeroize::{Zeroize, Zeroizing};

use crate::http::trusted_client;
use crate::identity::{decode_base64url, encode_base64url};
use crate::{Error, ErrorCode, Identity, Origin, Result, Trust};

pub const DEFAULT_PROVIDER: &str = "account.korero.chat";

const CONTEXT: &str = "korero-hosted-account-v1";
const RECOVERY_CONTEXT: &str = "korero-hosted-account-recovery-v1";
const MAX_ENCRYPTED_LENGTH: usize = 4 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = MAX_ENCRYPTED_LENGTH + 1024;
const MAX_REVISION: u64 = (1 << 53) - 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub origin: Origin,
    pub name: String,
    #[serde(default)]
    pub password_required: bool,
    #[serde(default = "enabled")]
    pub auto_connect: bool,
}

fn enabled() -> bool { true }

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkPassword {
    pub origin: Origin,
    pub server_id: String,
    pub password: String,
}

impl BookmarkPassword {
    pub fn is_valid(&self) -> bool {
        !self.server_id.is_empty() && !self.password.is_empty() && self.password.encode_utf16().count() <= 128
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPreferences {
    pub servers: Vec<Bookmark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_passwords: Option<Vec<BookmarkPassword>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Value>,
}

impl AccountPreferences {
    pub(crate) fn validate(&mut self) -> Result<()> {
        let mut origins = HashSet::new();
        self.servers.retain(|server| origins.insert(server.origin.clone()));
        if let Some(passwords) = &mut self.server_passwords {
            if !passwords.iter().all(BookmarkPassword::is_valid) {
                return Err(damaged());
            }
            passwords.retain(|entry| origins.contains(&entry.origin));
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    private_key: String,
    #[serde(flatten)]
    preferences: AccountPreferences,
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.private_key.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    encrypted_data: String,
    revision: u64,
}

impl Envelope {
    fn next_revision(&self) -> Result<u64> {
        self.revision.checked_add(1).filter(|revision| *revision <= MAX_REVISION)
            .ok_or_else(|| account_error("The account has reached its revision limit."))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryEnvelope {
    #[serde(flatten)]
    envelope: Envelope,
    wrapped_key: String,
}

/// A reusable sign-in credential and encryption key. Persist only in the device's secret store.
#[derive(Clone, Serialize, Deserialize)]
pub struct HostedAccount {
    origin: Origin,
    username: String,
    credential: String,
    key: String,
}

impl Drop for HostedAccount {
    fn drop(&mut self) {
        self.credential.zeroize();
        self.key.zeroize();
    }
}

pub struct HostedSession {
    pub account: HostedAccount,
    pub envelope: Envelope,
    pub identity: Identity,
    pub preferences: AccountPreferences,
}

impl HostedAccount {
    pub fn origin(&self) -> &Origin { &self.origin }

    pub fn username(&self) -> &str { &self.username }

    pub async fn open(provider: &str, name: &str, password: String, registration: Option<(Identity, AccountPreferences)>) -> Result<HostedSession> {
        let account = Self::with_password(provider_origin(provider)?, account_username(name)?, password).await?;
        match registration {
            Some((identity, preferences)) => account.register(identity, preferences).await,
            None => account.sign_in().await,
        }
    }

    async fn with_password(origin: Origin, username: String, password: String) -> Result<Self> {
        let password = Zeroizing::new(password);
        if password.chars().count() < 12 || password.encode_utf16().count() > 256 {
            return Err(account_error("Use a password between 12 and 256 characters."));
        }
        tokio::task::spawn_blocking(move || {
            let salt = binding(CONTEXT, &origin, &username);
            let mut master = Zeroizing::new([0; 32]);
            let params = Params::new(65_536, 3, 1, Some(32)).expect("valid account KDF parameters");
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(password.as_bytes(), &salt, master.as_mut())
                .map_err(|_| account_error("Could not prepare the account password."))?;
            let (credential, key) = derive_keys(master.as_ref(), &salt);
            Ok(Self { origin, username, credential, key: encode_base64url(key.as_ref()) })
        })
        .await
        .map_err(|_| account_error("Could not prepare the account password."))?
    }

    async fn register(self, identity: Identity, mut preferences: AccountPreferences) -> Result<HostedSession> {
        preferences.server_passwords.get_or_insert_with(Vec::new);
        preferences.validate()?;
        let envelope = self.seal_profile(&identity, &preferences, 1)?;
        let provider = Provider::new(&self.origin)?;
        let _: Value = self.request(&provider, "register", json!({ "encryptedData": envelope.encrypted_data })).await?;
        Ok(HostedSession { account: self, envelope, identity, preferences })
    }

    /// Signs in using either a password-derived credential or the credential from a device link.
    pub async fn sign_in(self) -> Result<HostedSession> {
        self.validate()?;
        let provider = Provider::new(&self.origin)?;
        let envelope = self.read(&provider).await?;
        self.restore(envelope)
    }

    pub fn restore(self, envelope: Envelope) -> Result<HostedSession> {
        self.validate()?;
        let (identity, preferences) = self.open_profile(&envelope, &*self.key_bytes()?)?;
        Ok(HostedSession { account: self, envelope, identity, preferences })
    }

    pub async fn transfer(&self, provider: &str, name: &str, password: String, identity: &Identity) -> Result<HostedSession> {
        let origin = provider_origin(provider)?;
        if origin == self.origin {
            return Err(account_error("Enter a different account provider."));
        }
        let next = Self::with_password(origin, account_username(name)?, password).await?;
        let session = self.clone().sign_in().await?;
        check_identity(identity, &session.identity)?;
        next.register(session.identity, session.preferences).await
    }

    /// Applies the edit to the latest provider revision. A concurrent write is retried with that
    /// device's changes included. An empty edit refreshes the cached profile.
    pub async fn update_preferences(
        &self,
        identity: &Identity,
        edit: impl Fn(&mut AccountPreferences),
    ) -> Result<(Envelope, AccountPreferences)> {
        let provider = Provider::new(&self.origin)?;
        for attempt in 0..3 {
            let envelope = self.read(&provider).await?;
            let (remote_identity, current) = self.open_profile(&envelope, &*self.key_bytes()?)?;
            check_identity(identity, &remote_identity)?;
            let mut updated = current.clone();
            edit(&mut updated);
            updated.validate()?;
            if updated == current {
                return Ok((envelope, current));
            }
            let next = self.seal_profile(identity, &updated, envelope.next_revision()?)?;
            let result: Result<Value> = self.request(&provider, "update", json!({
                "revision": envelope.revision, "encryptedData": next.encrypted_data,
            })).await;
            match result {
                Ok(_) => return Ok((next, updated)),
                Err(error) if status_is(&error, 409) && attempt < 2 => {}
                Err(error) => return Err(error),
            }
        }
        unreachable!("the last update yields a result");
    }

    pub async fn create_recovery_code(&self) -> Result<String> {
        let secret = Zeroizing::new(random::<32>());
        let code = encode_base64url(secret.as_ref());
        let salt = binding(RECOVERY_CONTEXT, &self.origin, &self.username);
        let (credential, key) = derive_keys(secret.as_ref(), &salt);
        let wrapped = encode_base64url(&seal(&key, self.key.as_bytes(), &salt)?);
        let provider = Provider::new(&self.origin)?;
        let _: Value = self.request(&provider, "recovery/setup", json!({ "recoveryCredential": credential, "wrappedKey": wrapped })).await?;
        Ok(code)
    }

    pub async fn reset_password(provider: &str, name: &str, code: &str, password: String) -> Result<HostedSession> {
        let origin = provider_origin(provider)?;
        let username = account_username(name)?;
        let code = code.trim();
        let secret = Zeroizing::new(parse_key(code).ok_or_else(|| account_error("Enter the 43-character recovery code you saved."))?);
        let salt = binding(RECOVERY_CONTEXT, &origin, &username);
        let (credential, key) = derive_keys(secret.as_ref(), &salt);
        let next = Self::with_password(origin, username, password).await?;
        let provider = Provider::new(&next.origin)?;
        for attempt in 0..3 {
            let recovery: RecoveryEnvelope = provider.request("recovery/read", json!({
                "username": next.username, "recoveryCredential": credential,
            })).await?;
            if recovery.wrapped_key.len() != 95 {
                return Err(damaged());
            }
            let wrapped = decode_base64url(&recovery.wrapped_key).map_err(|_| damaged())?;
            let plain = Zeroizing::new(unseal(&key, &wrapped, &salt)?);
            let previous_key = Zeroizing::new(std::str::from_utf8(&plain).ok().and_then(parse_key).ok_or_else(damaged)?);
            let (identity, preferences) = next.open_profile(&recovery.envelope, &previous_key)?;
            let envelope = next.seal_profile(&identity, &preferences, recovery.envelope.next_revision()?)?;
            let result: Result<Value> = provider.request("recovery/reset", json!({
                "username": next.username, "recoveryCredential": credential, "newCredential": next.credential,
                "revision": recovery.envelope.revision, "encryptedData": envelope.encrypted_data,
            })).await;
            match result {
                Ok(_) => return Ok(HostedSession { account: next, envelope, identity, preferences }),
                Err(error) if status_is(&error, 409) && attempt < 2 => {}
                Err(error) => return Err(error),
            }
        }
        unreachable!("the last password reset yields a result");
    }

    fn validate(&self) -> Result<()> {
        if account_username(&self.username).as_deref().ok() != Some(&self.username) || parse_key(&self.credential).is_none() {
            return Err(damaged());
        }
        self.key_bytes().map(drop)
    }

    fn key_bytes(&self) -> Result<Zeroizing<[u8; 32]>> {
        parse_key(&self.key).map(Zeroizing::new).ok_or_else(damaged)
    }

    fn additional_data(&self, revision: u64) -> Vec<u8> {
        serde_json::to_vec(&(CONTEXT, &self.origin, &self.username, revision)).expect("account binding is serializable")
    }

    fn seal_profile(&self, identity: &Identity, preferences: &AccountPreferences, revision: u64) -> Result<Envelope> {
        let profile = Profile { private_key: identity.private_key(), preferences: preferences.clone() };
        let plain = Zeroizing::new(serde_json::to_vec(&profile).map_err(|_| damaged())?);
        if plain.len() + 28 > MAX_ENCRYPTED_LENGTH * 3 / 4 {
            return Err(account_error("Your saved servers and themes exceed the account storage limit."));
        }
        let encrypted_data = encode_base64url(&seal(&*self.key_bytes()?, &plain, &self.additional_data(revision))?);
        Ok(Envelope { encrypted_data, revision })
    }

    fn open_profile(&self, envelope: &Envelope, key: &[u8; 32]) -> Result<(Identity, AccountPreferences)> {
        if envelope.encrypted_data.len() > MAX_ENCRYPTED_LENGTH || !(1..=MAX_REVISION).contains(&envelope.revision) {
            return Err(damaged());
        }
        let bytes = decode_base64url(&envelope.encrypted_data).map_err(|_| damaged())?;
        let plain = Zeroizing::new(unseal(key, &bytes, &self.additional_data(envelope.revision))?);
        let mut profile: Profile = serde_json::from_slice(&plain).map_err(|_| damaged())?;
        let identity = Identity::from_private_key(&profile.private_key).map_err(|_| damaged())?;
        profile.preferences.validate()?;
        Ok((identity, std::mem::take(&mut profile.preferences)))
    }

    async fn read(&self, provider: &Provider<'_>) -> Result<Envelope> {
        self.request(provider, "login", json!({})).await
    }

    async fn request<T: DeserializeOwned>(&self, provider: &Provider<'_>, action: &str, mut fields: Value) -> Result<T> {
        fields["username"] = json!(self.username);
        fields["credential"] = json!(self.credential);
        provider.request(action, fields).await
    }
}

struct Provider<'a> {
    origin: &'a Origin,
    client: reqwest::Client,
}

impl<'a> Provider<'a> {
    fn new(origin: &'a Origin) -> Result<Self> {
        let client = trusted_client(Trust::Public, Duration::from_secs(10)).map_err(|_| unreachable_provider())?;
        Ok(Self { origin, client })
    }

    async fn request<T: DeserializeOwned>(&self, action: &str, fields: Value) -> Result<T> {
        let url = format!("{}/api/v1/hosted-account/{action}", self.origin);
        let mut response = self.client.post(url).header("cache-control", "no-store").json(&fields).send().await
            .map_err(|_| unreachable_provider())?;
        let status = response.status();
        let recovering = matches!(action, "recovery/read" | "recovery/reset");
        let message = match status.as_u16() {
            401 if recovering => Some("Incorrect username or recovery code. A used or replaced code will no longer work."),
            401 => Some("Incorrect username or password."),
            404 if action.starts_with("recovery/") => Some("This account provider does not support password recovery."),
            _ => None,
        };
        if let Some(message) = message {
            return Err(rejected(status.as_u16(), message.to_owned()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unreachable_provider())? {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(damaged());
            }
            body.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let failure: Value = serde_json::from_slice(&body).unwrap_or_default();
            let message = failure["error"]["message"].as_str().unwrap_or("The account provider rejected the request.");
            return Err(rejected(status.as_u16(), message.to_owned()));
        }
        serde_json::from_slice(if body.is_empty() { b"null" } else { &body }).map_err(|_| damaged())
    }
}

fn provider_origin(value: &str) -> Result<Origin> {
    let value = value.trim();
    let source = if value.contains("://") { value.to_owned() } else { format!("https://{value}") };
    let invalid = || account_error("Enter an HTTPS account provider hostname, with an optional port.");
    let url = Url::parse(&source).map_err(|_| invalid())?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some()
        || url.path() != "/" || url.query().is_some() || url.fragment().is_some()
    {
        return Err(invalid());
    }
    url.origin().ascii_serialization().try_into().map_err(|_| invalid())
}

fn account_username(value: &str) -> Result<String> {
    let username = value.trim().to_lowercase();
    if !(4..=32).contains(&username.len()) || !username.as_bytes()[0].is_ascii_alphanumeric()
        || !username.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return Err(account_error("Use 4–32 characters. Start with a letter or digit and use only letters, digits, dots, underscores or hyphens."));
    }
    Ok(username)
}

fn check_identity(expected: &Identity, actual: &Identity) -> Result<()> {
    if expected.public_key() != actual.public_key() {
        return Err(account_error("The account identity changed. Sign out and sign in again."));
    }
    Ok(())
}

fn binding(context: &str, origin: &Origin, username: &str) -> Vec<u8> {
    serde_json::to_vec(&(context, origin, username)).expect("account binding is serializable")
}

fn derive_keys(master: &[u8], salt: &[u8]) -> (String, Zeroizing<[u8; 32]>) {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), master);
    let mut credential = Zeroizing::new([0; 32]);
    let mut key = Zeroizing::new([0; 32]);
    hkdf.expand(b"authentication", credential.as_mut()).expect("valid HKDF output length");
    hkdf.expand(b"encryption", key.as_mut()).expect("valid HKDF output length");
    (encode_base64url(credential.as_ref()), key)
}

fn parse_key(value: &str) -> Option<[u8; 32]> {
    if value.len() != 43 {
        return None;
    }
    Zeroizing::new(decode_base64url(value).ok()?).as_slice().try_into().ok()
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

pub(crate) fn seal(key: &[u8; 32], plain: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let iv = random::<12>();
    let cipher = Aes256Gcm::new_from_slice(key).expect("32-byte key");
    let sealed = cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: plain, aad })
        .map_err(|_| account_error("Could not encrypt the account data."))?;
    let mut bytes = iv.to_vec();
    bytes.extend(sealed);
    Ok(bytes)
}

pub(crate) fn unseal(key: &[u8; 32], bytes: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() <= 12 + 16 {
        return Err(damaged());
    }
    let (iv, ciphertext) = bytes.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).expect("32-byte key");
    cipher.decrypt(Nonce::from_slice(iv), Payload { msg: ciphertext, aad }).map_err(|_| damaged())
}

fn rejected(status: u16, message: String) -> Error {
    let code = match status {
        401 => ErrorCode::AuthFailed,
        404 => ErrorCode::NotFound,
        409 => ErrorCode::Conflict,
        _ => ErrorCode::Other(status.to_string()),
    };
    Error::Server { code, message, status: Some(status) }
}

fn status_is(error: &Error, status: u16) -> bool {
    matches!(error, Error::Server { status: Some(actual), .. } if *actual == status)
}

fn unreachable_provider() -> Error {
    Error::Network("Could not reach the account provider. Check its address and HTTPS certificate.".into())
}

fn damaged() -> Error {
    account_error("The account data could not be decrypted or is damaged.")
}

fn account_error(message: &str) -> Error {
    Error::Identity(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_link::{self, LinkedIdentity};

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/vectors/hosted-account.json")).unwrap()
    }

    fn fixture_public_key() -> String {
        let vector: Value = serde_json::from_str(include_str!("../tests/vectors/identity.json")).unwrap();
        vector["publicKey"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn restores_a_profile_created_by_the_typescript_client() {
        let vector = fixture();
        let origin = provider_origin(vector["provider"].as_str().unwrap()).unwrap();
        let username = vector["username"].as_str().unwrap().to_owned();
        let account = HostedAccount::with_password(origin, username, vector["password"].as_str().unwrap().to_owned()).await.unwrap();
        assert_eq!(account.credential, vector["credential"].as_str().unwrap());
        let envelope = serde_json::from_value(vector["envelope"].clone()).unwrap();
        let restored = account.restore(envelope).unwrap();
        assert_eq!(restored.identity.public_key(), fixture_public_key());
        assert!(!restored.preferences.servers[0].auto_connect);
        assert!(restored.preferences.servers[1].auto_connect);
        let passwords = restored.preferences.server_passwords.unwrap();
        assert_eq!(passwords[0].server_id, "sample-voice-server");
        assert_eq!(passwords[0].password, "fixture-voice-password");
        assert_eq!(restored.preferences.appearance.unwrap()["glassIntensity"], 65);
    }

    #[test]
    fn imports_typescript_hosted_and_local_device_links() {
        let vector = fixture();
        let read = |name: &str| {
            let entry = &vector[name];
            device_link::open(entry["payload"].as_str().unwrap(), entry["code"].as_str().unwrap()).unwrap()
        };
        let LinkedIdentity::Hosted(account) = read("hostedLink") else { panic!("expected a hosted link") };
        let envelope = serde_json::from_value(vector["envelope"].clone()).unwrap();
        assert_eq!(account.restore(envelope).unwrap().identity.public_key(), fixture_public_key());

        let LinkedIdentity::Local { identity, username, preferences } = read("localLink") else { panic!("expected a local link") };
        assert_eq!(identity.public_key(), fixture_public_key());
        assert_eq!(username, "Local Member");
        assert_eq!(preferences.servers[0].origin.as_str(), "https://voice.example.org:9443");
        assert_eq!(preferences.server_passwords.unwrap()[0].server_id, "sample-voice-server");
    }
}
