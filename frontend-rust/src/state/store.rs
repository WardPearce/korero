//! What the client remembers between runs.
//!
//! - `profile.json` in the config directory: display name, saved servers (origin, server ID,
//!   certificate trust), audio preferences and member volumes. Nothing secret.
//! - The OS credential store (Secret Service, Keychain or Credential Manager): the identity's
//!   private key and each server's device credentials, as `docs/authentication.md` asks. When no
//!   credential store is reachable, they go to an owner-only `secrets.json` instead.
//!
//! `KORERO_GPUI_PROFILE=<name>` keeps a separate profile, for running two clients side by side.

use std::collections::BTreeMap;
use std::path::PathBuf;

use korero_client::{Credentials, Identity, Origin, Trust};
use serde::{Deserialize, Serialize};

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

fn session_key(origin: &Origin) -> String {
    format!("session:{origin}")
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
        let path = self.path("profile.json").ok_or("No config directory is available.")?;
        write_private(&path, &serde_json::to_string_pretty(profile).unwrap())
    }

    // Secrets --------------------------------------------------------------------------------

    fn read_secret(&self, key: &str) -> Result<Option<String>, String> {
        match self.backend {
            SecretBackend::Keyring => match keyring::Entry::new(&self.service, key).and_then(|entry| entry.get_password()) {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(format!("Couldn’t read from the credential store: {error}")),
            },
            SecretBackend::File => Ok(self.secret_file().remove(key)),
        }
    }

    fn write_secret(&self, key: &str, value: Option<&str>) -> Result<(), String> {
        match self.backend {
            SecretBackend::Keyring => {
                let entry = keyring::Entry::new(&self.service, key).map_err(|e| e.to_string())?;
                match value {
                    Some(value) => entry.set_password(value).map_err(|e| format!("Couldn’t save to the credential store: {e}")),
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
                let path = self.path("secrets.json").ok_or("No config directory is available.")?;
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

    pub fn forget_identity(&self) {
        let _ = self.write_secret(IDENTITY_KEY, None);
    }

    pub fn session(&self, origin: &Origin) -> Option<StoredSession> {
        self.read_secret(&session_key(origin)).ok().flatten().and_then(|text| serde_json::from_str(&text).ok())
    }

    pub fn save_session(&self, origin: &Origin, session: &StoredSession) -> Result<(), String> {
        self.write_secret(&session_key(origin), Some(&serde_json::to_string(session).unwrap()))
    }

    pub fn forget_session(&self, origin: &Origin) {
        let _ = self.write_secret(&session_key(origin), None);
    }
}

/// Writes a file readable only by its owner, replacing it atomically.
fn write_private(path: &std::path::Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("Invalid config path.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(|e| e.to_string())?;
    file.write_all(contents.as_bytes()).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, path).map_err(|e| e.to_string())
}
