//! The computer's own key store for the Market Data key and secret (rule K2, decision 0019): Windows Credential Manager
//! or the Linux Secret Service, through the keyring crates. Never a file, the database, a log or a screen. For
//! development and tests the settings can choose a store in memory instead (`[market_data] key_store = "memory"`),
//! which forgets the keys when the app closes.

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

/// Why the key store could not be used. The words are shown on the Market Data screen; they never hold a key.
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

/// The key store the engine uses. Cheap to clone.
#[derive(Clone)]
pub struct KeyStore {
    kind: KeyStoreKind,
    /// The entry's service name, such as "AlgoTrade Market Data" (the product name comes from the brand file).
    service: String,
    memory: Arc<Mutex<Option<String>>>,
    /// The system store once opened. Opening is tried again on the next use after a failure (a locked or not yet
    /// started Secret Service).
    system: Arc<Mutex<Option<Arc<keyring_core::CredentialStore>>>>,
}

impl fmt::Debug for KeyStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyStore").field("kind", &self.kind).field("service", &self.service).finish_non_exhaustive()
    }
}

impl KeyStore {
    pub fn new(kind: KeyStoreKind, product: &str) -> Self {
        Self {
            kind,
            service: format!("{product} Market Data"),
            memory: Arc::new(Mutex::new(None)),
            system: Arc::new(Mutex::new(None)),
        }
    }

    pub fn kind(&self) -> KeyStoreKind {
        self.kind
    }

    /// The provider's keys, if any are stored.
    pub async fn load(&self, provider: &str) -> Result<Option<StoredKeys>, KeyStoreError> {
        let text = match self.kind {
            KeyStoreKind::Memory => self.memory_slot().clone(),
            KeyStoreKind::System => {
                let entry = self.system_entry(provider).await?;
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

    /// Stores the provider's keys, replacing any before.
    pub async fn save(&self, provider: &str, keys: &StoredKeys) -> Result<(), KeyStoreError> {
        let text = serde_json::to_string(&EntryText {
            key: keys.key.expose().to_owned(),
            secret: keys.secret.expose().to_owned(),
        })
        .map_err(|e| KeyStoreError::Refused(e.to_string()))?;
        match self.kind {
            KeyStoreKind::Memory => {
                *self.memory_slot() = Some(text);
                Ok(())
            }
            KeyStoreKind::System => {
                let entry = self.system_entry(provider).await?;
                blocking(move || entry.set_password(&text).map_err(|e| refused(&e))).await
            }
        }
    }

    /// Removes the provider's keys; nothing stored is not an error.
    pub async fn remove(&self, provider: &str) -> Result<(), KeyStoreError> {
        match self.kind {
            KeyStoreKind::Memory => {
                *self.memory_slot() = None;
                Ok(())
            }
            KeyStoreKind::System => {
                let entry = self.system_entry(provider).await?;
                blocking(move || match entry.delete_credential() {
                    Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
                    Err(e) => Err(refused(&e)),
                })
                .await
            }
        }
    }

    fn memory_slot(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.memory.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn system_entry(&self, provider: &str) -> Result<keyring_core::Entry, KeyStoreError> {
        let opened = Arc::clone(&self.system);
        let store = blocking(move || {
            let mut opened = opened.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(store) = opened.as_ref() {
                return Ok(Arc::clone(store));
            }
            let store = open_system_store().map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
            *opened = Some(Arc::clone(&store));
            Ok(store)
        })
        .await?;
        keyring_core::Entry::new_in_store(&store, &self.service, provider).map_err(|e| refused(&e))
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
