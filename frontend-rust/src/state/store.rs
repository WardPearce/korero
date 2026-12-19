//! What the client remembers between runs.
//!
//! - `profile.json` in the config directory: display name, saved servers (origin, server ID,
//!   certificate trust), audio preferences and member volumes. Nothing secret.
//! - The OS credential store (Secret Service, Keychain or Credential Manager): the identity's
//!   private key, hosted sign-in, server passwords and device credentials. When no credential
//!   store is reachable, they go to an owner-only `secrets.json` instead. Hosted profile caches
//!   contain only the provider's encrypted envelope.
//!
//! `KORERO_GPUI_PROFILE=<name>` keeps a separate profile, for running two clients side by side.

use crate::i18n::{t, t_with};
use std::collections::BTreeMap;
use std::path::PathBuf;

use korero_client::hosted::{Bookmark, BookmarkPassword, Envelope, HostedAccount, HostedSession};
use korero_client::{Credentials, Identity, Origin, Trust};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedServer {
    pub origin: Origin,
    pub server_id: String,
    pub name: String,
    pub trust: Trust,
    #[serde(default)]
    pub password_required: bool,
    /// Connect when the client starts.
    #[serde(default = "auto_connect_default")]
    pub auto_connect: bool,
}

impl SavedServer {
    pub fn bookmark(&self) -> Bookmark {
        Bookmark {
            origin: self.origin.clone(), name: self.name.clone(),
            password_required: self.password_required, auto_connect: self.auto_connect,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownServer {
    pub server_id: String,
    pub trust: Trust,
}

fn auto_connect_default() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// The display name new server accounts start with.
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub servers: Vec<SavedServer>,
    /// Trust is a decision made on this device. Provider bookmarks don't include it.
    #[serde(default)]
    pub known_servers: BTreeMap<Origin, KnownServer>,
    /// The Audio settings page.
    #[serde(default)]
    pub audio: super::audio_prefs::AudioPreferences,
    /// Notification sounds and speech preferences for this device profile.
    #[serde(default)]
    pub notifications: super::notifications::preferences::Preferences,
    /// Per-person playback volume (percent) by server ID, then account ID. Only changed volumes
    /// are kept.
    #[serde(default)]
    pub member_volumes: std::collections::HashMap<String, std::collections::HashMap<String, u32>>,
    /// The Shortcuts page, besides the talk shortcut (which is in `audio`).
    #[serde(default)]
    pub shortcuts: super::shortcuts::Shortcuts,
    /// General, Chat and Screen sharing settings.
    #[serde(default)]
    pub preferences: super::prefs::Preferences,
    /// The rail's server order on this device, by origin. Servers missing from it go last.
    #[serde(default)]
    pub server_order: Vec<Origin>,
}

/// Device credentials for one server, bound to the server ID they were issued by.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSession {
    pub server_id: String,
    pub credentials: Credentials,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretBackend {
    Keyring,
    File,
}

pub struct Store {
    dir: Option<PathBuf>,
    service: String,
    backend: SecretBackend,
}

const IDENTITY_KEY: &str = "identity";
const MODE_KEY: &str = "identity-mode";

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IdentityMode {
    Local,
    SignedOut,
    Hosted { cache: Uuid, account: HostedAccount },
}

fn session_key(origin: &Origin, public_key: &str) -> String {
    format!("session:{public_key}:{origin}")
}

impl Store {
    pub fn open() -> Store {
        let profile = std::env::var("KORERO_GPUI_PROFILE").ok().filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let base = crate::appearance::Appearance::path().and_then(|path| path.parent().map(PathBuf::from));
        let dir = match &profile {
            Some(name) => base.map(|base| base.join("profiles").join(name)),
            None => base,
        };
        let service = match &profile {
            Some(name) => format!("chat.korero.gpui.{name}"),
            None => "chat.korero.gpui".to_owned(),
        };
        let backend = match keyring::Entry::new(&service, "probe").and_then(|entry| entry.get_password()) {
            Ok(_) | Err(keyring::Error::NoEntry) => SecretBackend::Keyring,
            Err(error) => {
                eprintln!("korero: the OS credential store is unavailable ({error}); keeping secrets in an owner-only file");
                SecretBackend::File
            }
        };
        Store { dir, service, backend }
    }

    pub(super) fn path(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(name))
    }

    pub fn load_profile(&self) -> Profile {
        self.path("profile.json")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_profile(&self, profile: &Profile) -> Result<(), String> {
        let path = self.path("profile.json").ok_or(t("native.state.store.noConfigDirectoryIsAvailable"))?;
        write_private(&path, &serde_json::to_string_pretty(profile).unwrap())
    }

    // Secrets --------------------------------------------------------------------------------

    fn read_secret(&self, key: &str) -> Result<Option<String>, String> {
        match self.backend {
            SecretBackend::Keyring => match keyring::Entry::new(&self.service, key).and_then(|entry| entry.get_password()) {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(t_with("native.state.store.couldntReadFromCredentialStore", &[("error", &error)])),
            },
            SecretBackend::File => Ok(self.secret_file().remove(key)),
        }
    }

    fn write_secret(&self, key: &str, value: Option<&str>) -> Result<(), String> {
        match self.backend {
            SecretBackend::Keyring => {
                let entry = keyring::Entry::new(&self.service, key).map_err(|e| e.to_string())?;
                match value {
                    Some(value) => entry.set_password(value).map_err(|e| t_with("native.state.store.couldntSaveToCredentialStore", &[("e", &e)])),
                    None => match entry.delete_credential() {
                        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                        Err(error) => Err(error.to_string()),
                    },
                }
            }
            SecretBackend::File => {
                let mut secrets = self.secret_file();
                match value {
                    Some(value) => secrets.insert(key.to_owned(), value.to_owned()),
                    None => secrets.remove(key),
                };
                let path = self.path("secrets.json").ok_or(t("native.state.store.noConfigDirectoryIsAvailable"))?;
                write_private(&path, &serde_json::to_string(&secrets).unwrap())
            }
        }
    }

    fn secret_file(&self) -> BTreeMap<String, String> {
        self.path("secrets.json")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn identity(&self) -> Result<Option<Identity>, String> {
        match self.read_secret(IDENTITY_KEY)? {
            Some(key) => Identity::from_private_key(&key).map(Some).map_err(|e| e.to_string()),
            None => Ok(None),
        }
    }

    pub fn save_identity(&self, identity: &Identity) -> Result<(), String> {
        self.write_secret(IDENTITY_KEY, Some(&identity.private_key()))
    }

    pub fn identity_mode(&self) -> Result<IdentityMode, String> {
        self.read_secret(MODE_KEY)?
            .map(|text| serde_json::from_str(&text).map_err(|_| t("native.state.store.couldntReadSavedSignIn").to_owned()))
            .unwrap_or(Ok(IdentityMode::Local))
    }

    pub fn select_identity(&self, mode: &IdentityMode) -> Result<(), String> {
        let previous = self.identity_mode().ok();
        self.write_secret(MODE_KEY, Some(&serde_json::to_string(mode).expect("serializable sign-in")))?;
        if let Some(IdentityMode::Hosted { cache, .. }) = previous {
            if !matches!(mode, IdentityMode::Hosted { cache: current, .. } if *current == cache) {
                self.remove_hosted_cache(cache);
            }
        }
        Ok(())
    }

    pub fn save_hosted(&self, session: &HostedSession) -> Result<Uuid, String> {
        let cache = Uuid::new_v4();
        self.cache_hosted(cache, &session.envelope)?;
        let mode = IdentityMode::Hosted { cache, account: session.account.clone() };
        if let Err(error) = self.select_identity(&mode) {
            self.remove_hosted_cache(cache);
            return Err(error);
        }
        Ok(cache)
    }

    pub fn restore_hosted(&self, cache: Uuid, account: HostedAccount) -> Result<HostedSession, String> {
        let path = self.hosted_cache(cache)?;
        let text = std::fs::read_to_string(path).map_err(|error| t_with("native.state.store.couldntReadCachedHostedAccount", &[("error", &error)]))?;
        let envelope = serde_json::from_str(&text).map_err(|_| t("native.state.store.cachedHostedAccountIsDamaged").to_owned())?;
        account.restore(envelope).map_err(|error| error.to_string())
    }

    fn hosted_cache(&self, cache: Uuid) -> Result<PathBuf, String> {
        self.path(&format!("hosted-{cache}.json")).ok_or_else(|| t("native.state.store.noConfigDirectoryIsAvailable").to_owned())
    }

    pub fn cache_hosted(&self, cache: Uuid, envelope: &Envelope) -> Result<(), String> {
        write_private(&self.hosted_cache(cache)?, &serde_json::to_string(envelope).expect("serializable envelope"))
    }

    fn remove_hosted_cache(&self, cache: Uuid) {
        if let Ok(path) = self.hosted_cache(cache) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub fn bookmark_password(&self, origin: &Origin) -> Option<BookmarkPassword> {
        self.read_secret(&format!("password:{origin}")).ok().flatten()
            .and_then(|value| serde_json::from_str(&value).ok())
    }

    pub fn save_bookmark_password(&self, entry: &BookmarkPassword) -> Result<(), String> {
        self.write_secret(&format!("password:{}", entry.origin), Some(&serde_json::to_string(entry).expect("serializable password")))
    }

    pub fn forget_bookmark_password(&self, origin: &Origin) {
        let _ = self.write_secret(&format!("password:{origin}"), None);
    }

    pub fn session(&self, origin: &Origin, public_key: &str) -> Option<StoredSession> {
        let scoped = self.read_secret(&session_key(origin, public_key)).ok().flatten();
        // Older builds only wrote sessions for the device's local identity.
        scoped.or_else(|| self.legacy_session(origin, public_key).map(|(_, text)| text))
            .and_then(|text| serde_json::from_str(&text).ok())
    }

    pub fn save_session(&self, origin: &Origin, public_key: &str, session: &StoredSession) -> Result<(), String> {
        self.write_secret(&session_key(origin, public_key), Some(&serde_json::to_string(session).unwrap()))
    }

    pub fn forget_session(&self, origin: &Origin, public_key: &str) {
        let _ = self.write_secret(&session_key(origin, public_key), None);
        if let Some((key, _)) = self.legacy_session(origin, public_key) {
            let _ = self.write_secret(&key, None);
        }
    }

    fn legacy_session(&self, origin: &Origin, public_key: &str) -> Option<(String, String)> {
        let key = format!("session:{origin}");
        // Avoid reading the identity from the credential store when there is no legacy session.
        let value = self.read_secret(&key).ok().flatten()?;
        self.identity().ok().flatten().filter(|identity| identity.public_key() == public_key).map(|_| (key, value))
    }
}

/// Writes a file readable only by its owner, replacing it atomically.
pub(super) fn write_private(path: &std::path::Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or(t("native.state.store.invalidConfigPath"))?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(contents.as_bytes()).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path).map(drop).map_err(|e| e.to_string())
}
