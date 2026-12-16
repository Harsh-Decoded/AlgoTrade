//! The computer's own key store (decision 0019): Windows Credential Manager or the Linux Secret Service, through the
//! keyring crates. It keeps the Market Data key and secret (brief ALG-5 rule K2), each client account's key, secret
//! and day's session (brief ALG-6 rules A4 and B4), each strategy's secret code (brief ALG-7 rule A10) and the app's
//! own database passwords (brief ALG-10 rule C4), each under its own entry name. Never a file, the database, a log or
//! a screen. For development and tests the settings can choose a store in memory instead (`key_store = "memory"`
//! under `[market_data]`, `[accounts]`, `[strategies]` or `[database]`), which forgets everything when the app closes.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::platform::config::Secret;

/// Which store the settings chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStoreKind {
    /// Windows Credential Manager or the Linux Secret Service.
    System,
    /// In memory, forgotten when the app closes (development and tests).
    Memory,
}

impl KeyStoreKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            KeyStoreKind::System => "system",
            KeyStoreKind::Memory => "memory",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [KeyStoreKind::System, KeyStoreKind::Memory].into_iter().find(|kind| kind.as_str() == text)
    }
}

/// A provider's key and secret.
#[derive(Clone)]
pub struct StoredKeys {
    pub key: Secret,
    pub secret: Secret,
}

impl fmt::Debug for StoredKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StoredKeys([redacted])")
    }
}

/// The longest text a byte entry holds: Windows keeps at most 2,560 bytes per credential.
const MAX_ENTRY_BYTES: usize = 2560;

/// Why the key store could not be used. The words are shown on the screens; they never hold a key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KeyStoreError {
    #[error("this computer has no key store that can keep the keys ({0})")]
    Unavailable(String),
    #[error("the key store refused: {0}")]
    Refused(String),
}

/// The key and secret as one entry, so they are saved and removed together.
#[derive(Serialize, Deserialize)]
struct EntryText {
    key: String,
    secret: String,
}

/// The key store the engine uses, for one service name. Cheap to clone; clones share the store.
#[derive(Clone)]
pub struct KeyStore {
    kind: KeyStoreKind,
    /// The entries' service name, such as "AlgoTrade Market Data" (the product name comes from the brand file).
    service: String,
    /// The memory store's entries, by name.
    memory: Arc<Mutex<HashMap<String, String>>>,
    /// The system store once opened. Opening is tried again on the next use after a failure (a locked or not yet
    /// started Secret Service).
    system: Arc<Mutex<OpenedStore>>,
}

impl fmt::Debug for KeyStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyStore").field("kind", &self.kind).field("service", &self.service).finish_non_exhaustive()
    }
}

impl KeyStore {
    /// The Market Data keys' store ("<product> Market Data").
    pub fn new(kind: KeyStoreKind, product: &str) -> Self {
        Self::named(kind, format!("{product} Market Data"))
    }

    /// The client accounts' store ("<product> Client accounts"): each account's keys and day's session.
    pub fn for_accounts(kind: KeyStoreKind, product: &str) -> Self {
        Self::named(kind, format!("{product} Client accounts"))
    }

    /// The strategies' store ("<product> Strategies"): each strategy's secret code.
    pub fn for_strategies(kind: KeyStoreKind, product: &str) -> Self {
        Self::named(kind, format!("{product} Strategies"))
    }

    /// The alert address's store ("<product> Alert address"): the Let's Encrypt account key and each certificate's
    /// private key (brief ALG-7 rule F8).
    pub fn for_alert_address(kind: KeyStoreKind, product: &str) -> Self {
        Self::named(kind, format!("{product} Alert address"))
    }

    /// The app's own database's store ("<product> Database"): its two passwords (brief ALG-10 rule C4).
    pub fn for_database(kind: KeyStoreKind, product: &str) -> Self {
        Self::named(kind, format!("{product} Database"))
    }

    fn named(kind: KeyStoreKind, service: String) -> Self {
        Self {
            kind,
            service,
            memory: Arc::new(Mutex::new(HashMap::new())),
            system: Arc::new(Mutex::new(OpenedStore(None))),
        }
    }

    pub fn kind(&self) -> KeyStoreKind {
        self.kind
    }

    /// The key and secret kept under `entry` (such as "xts" for Market Data), if any.
    pub async fn load(&self, entry: &str) -> Result<Option<StoredKeys>, KeyStoreError> {
        let text = match self.kind {
            KeyStoreKind::Memory => self.memory_entries().get(entry).cloned(),
            KeyStoreKind::System => {
                let entry = self.system_entry(entry).await?;
                blocking(move || match entry.get_password() {
                    Ok(text) => Ok(Some(text)),
                    Err(keyring_core::Error::NoEntry) => Ok(None),
                    Err(e) => Err(refused(&e)),
                })
                .await?
            }
        };
        let Some(text) = text else { return Ok(None) };
        let entry: EntryText = serde_json::from_str(&text)
            .map_err(|_| KeyStoreError::Refused("the stored entry is not in the expected form".to_owned()))?;
        Ok(Some(StoredKeys { key: Secret::new(entry.key), secret: Secret::new(entry.secret) }))
    }

    /// Keeps a key and secret under `entry`, replacing any before.
    pub async fn save(&self, entry: &str, keys: &StoredKeys) -> Result<(), KeyStoreError> {
        let text = serde_json::to_string(&EntryText {
            key: keys.key.expose().to_owned(),
            secret: keys.secret.expose().to_owned(),
        })
        .map_err(|e| KeyStoreError::Refused(e.to_string()))?;
        match self.kind {
            KeyStoreKind::Memory => {
                self.memory_entries().insert(entry.to_owned(), text);
                Ok(())
            }
            KeyStoreKind::System => {
                let entry = self.system_entry(entry).await?;
                blocking(move || entry.set_password(&text).map_err(|e| refused(&e))).await
            }
        }
    }

    /// The text kept under `entry` by [`KeyStore::save_text`], such as a client account's day's session.
    pub async fn load_text(&self, entry: &str) -> Result<Option<Secret>, KeyStoreError> {
        let text = match self.kind {
            KeyStoreKind::Memory => self.memory_entries().get(entry).cloned(),
            KeyStoreKind::System => {
                let entry = self.system_entry(entry).await?;
                blocking(move || match entry.get_secret() {
                    Ok(bytes) => String::from_utf8(bytes)
                        .map(Some)
                        .map_err(|_| KeyStoreError::Refused("the stored entry is not in the expected form".to_owned())),
                    Err(keyring_core::Error::NoEntry) => Ok(None),
                    Err(e) => Err(refused(&e)),
                })
                .await?
            }
        };
        Ok(text.map(Secret::new))
    }

    /// Keeps a text of up to 2,560 bytes under `entry`, replacing any before. Kept as bytes, not as a password, so
    /// Windows' limit counts bytes rather than UTF-16 characters.
    pub async fn save_text(&self, entry: &str, text: &Secret) -> Result<(), KeyStoreError> {
        let text = text.expose().to_owned();
        if text.len() > MAX_ENTRY_BYTES {
            return Err(KeyStoreError::Refused(format!("the entry is longer than {MAX_ENTRY_BYTES} bytes")));
        }
        match self.kind {
            KeyStoreKind::Memory => {
                self.memory_entries().insert(entry.to_owned(), text);
                Ok(())
            }
            KeyStoreKind::System => {
                let entry = self.system_entry(entry).await?;
                blocking(move || entry.set_secret(text.as_bytes()).map_err(|e| refused(&e))).await
            }
        }
    }

    /// Removes what is kept under `entry`; nothing stored is not an error.
    pub async fn remove(&self, entry: &str) -> Result<(), KeyStoreError> {
        match self.kind {
            KeyStoreKind::Memory => {
                self.memory_entries().remove(entry);
                Ok(())
            }
            KeyStoreKind::System => {
                let entry = self.system_entry(entry).await?;
                blocking(move || match entry.delete_credential() {
                    Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
                    Err(e) => Err(refused(&e)),
                })
                .await
            }
        }
    }

    fn memory_entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.memory.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn system_entry(&self, entry: &str) -> Result<keyring_core::Entry, KeyStoreError> {
        let opened = Arc::clone(&self.system);
        let store = blocking(move || {
            let mut opened = opened.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(store) = opened.0.as_ref() {
                return Ok(Arc::clone(store));
            }
            let store = open_system_store().map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
            opened.0 = Some(Arc::clone(&store));
            Ok(store)
        })
        .await?;
        keyring_core::Entry::new_in_store(&store, &self.service, entry).map_err(|e| refused(&e))
    }
}

/// The opened system store, which closes off the async workers when the last copy of its [`KeyStore`] goes: the Linux
/// Secret Service store's D-Bus connection runs a runtime of its own when it is dropped, which panics on a Tokio worker
/// thread (found by the installer's smoke test, brief ALG-10 rule B6).
struct OpenedStore(Option<Arc<keyring_core::CredentialStore>>);

impl Drop for OpenedStore {
    fn drop(&mut self) {
        if let Some(store) = self.0.take()
            && tokio::runtime::Handle::try_current().is_ok()
        {
            // A thread of its own is outside every runtime.
            std::thread::spawn(move || drop(store));
        }
    }
}

/// Runs a key store call off the async workers: the platform stores answer synchronously.
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, KeyStoreError> + Send + 'static,
) -> Result<T, KeyStoreError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| KeyStoreError::Refused(e.to_string()))?
}

fn refused(error: &keyring_core::Error) -> KeyStoreError {
    match error {
        keyring_core::Error::NoStorageAccess(e) => KeyStoreError::Unavailable(e.to_string()),
        other => KeyStoreError::Refused(other.to_string()),
    }
}

#[cfg(target_os = "linux")]
fn open_system_store() -> keyring_core::Result<Arc<keyring_core::CredentialStore>> {
    let store: Arc<keyring_core::CredentialStore> = zbus_secret_service_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(windows)]
fn open_system_store() -> keyring_core::Result<Arc<keyring_core::CredentialStore>> {
    let store: Arc<keyring_core::CredentialStore> = windows_native_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_system_store() -> keyring_core::Result<Arc<keyring_core::CredentialStore>> {
    Err(keyring_core::Error::NotSupportedByStore("only Windows and Linux are supported (decision 0004)".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn k2_the_memory_store_keeps_key_and_secret_together_until_removed() {
        let store = KeyStore::new(KeyStoreKind::Memory, "AlgoTrade");
        assert!(store.load("xts").await.unwrap().is_none());
        let keys = StoredKeys { key: Secret::new("k-1"), secret: Secret::new("s-1") };
        store.save("xts", &keys).await.unwrap();
        let loaded = store.load("xts").await.unwrap().unwrap();
        assert_eq!((loaded.key.expose(), loaded.secret.expose()), ("k-1", "s-1"));
        store.clone().remove("xts").await.unwrap();
        assert!(store.load("xts").await.unwrap().is_none(), "clones share the store");
        store.remove("xts").await.unwrap();
    }

    #[tokio::test]
    async fn a4_entries_are_kept_apart_by_name_and_texts_beside_keys() {
        let store = KeyStore::for_accounts(KeyStoreKind::Memory, "AlgoTrade");
        let keys = |key: &str| StoredKeys { key: Secret::new(key), secret: Secret::new("s") };
        store.save("a.keys", &keys("key-a")).await.unwrap();
        store.save("b.keys", &keys("key-b")).await.unwrap();
        store.save_text("a.session", &Secret::new("{\"token\":\"t\"}")).await.unwrap();
        assert_eq!(store.load("a.keys").await.unwrap().unwrap().key.expose(), "key-a");
        assert_eq!(store.load("b.keys").await.unwrap().unwrap().key.expose(), "key-b");
        assert_eq!(store.load_text("a.session").await.unwrap().unwrap().expose(), "{\"token\":\"t\"}");
        store.remove("a.keys").await.unwrap();
        assert!(store.load("a.keys").await.unwrap().is_none());
        assert!(store.load("b.keys").await.unwrap().is_some(), "removing one entry keeps the others");
        assert!(store.load_text("b.session").await.unwrap().is_none());
        let too_long = Secret::new("x".repeat(MAX_ENTRY_BYTES + 1));
        assert!(matches!(store.save_text("b.session", &too_long).await, Err(KeyStoreError::Refused(_))));
    }

    #[test]
    fn k2_debug_output_never_shows_the_keys() {
        let keys = StoredKeys { key: Secret::new("key-value-7"), secret: Secret::new("secret-value-7") };
        let shown = format!("{keys:?} {:?}", KeyStore::new(KeyStoreKind::Memory, "AlgoTrade"));
        assert!(!shown.contains("key-value-7") && !shown.contains("secret-value-7"), "{shown}");
    }

    #[test]
    fn the_setting_names_the_two_stores() {
        assert_eq!(KeyStoreKind::parse("system"), Some(KeyStoreKind::System));
        assert_eq!(KeyStoreKind::parse("memory"), Some(KeyStoreKind::Memory));
        assert_eq!(KeyStoreKind::parse("file"), None, "there is no file store");
    }
}
