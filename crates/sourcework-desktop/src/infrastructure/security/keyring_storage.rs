//! Secure Credential Storage using OS Keyring
//!
//! Stores sensitive credentials (API keys, passwords) in the operating system's secure keyring:
//! - Windows: Windows Credential Manager
//! - macOS: Keychain
//! - Linux: Secret Service API / libsecret
//!
//! This is a CRITICAL SECURITY FIX - never store API keys in plaintext!

use keyring::Entry;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::lock_unpoisoned;
use sourcework_core::shared::security::{delete_both_secrets, take_former_secret};
use std::collections::HashMap;
use std::sync::Mutex;
use tracing::{error, info, warn};
use zeroize::Zeroizing;

/// Service name for keyring entries
const SERVICE_NAME: &str = "tech.sourcework.desktop.credentials";
/// What the service was called while the app was Lattice.
const FORMER_SERVICE_NAME: &str = "com.lattice.lattice";

/// Returns `true` when running inside a Cargo test binary so tests never
/// touch or prompt the user's real OS keyring unless `SOURCEWORK_USE_OS_KEYRING`
/// is explicitly set.
pub fn should_isolate_os_keyring() -> bool {
    sourcework_core::shared::security::should_isolate_os_keyring_in_test(cfg!(test))
}

#[derive(Default)]
struct SessionCache {
    /// Monotonically incremented on every mutation (`store`/`delete`) so a
    /// concurrent `get` whose OS keyring read completed after a write can
    /// never overwrite the newer cached value (ABA cache poisoning).
    generation: u64,
    entries: HashMap<String, Option<Zeroizing<String>>>,
}

enum Backend {
    InMemory(Mutex<HashMap<String, Zeroizing<String>>>),
    OsKeyring {
        service: String,
        former_service: Option<&'static str>,
        cache: Mutex<SessionCache>,
        /// Serializes OS keyring mutations (`store`/`delete`) so backend state
        /// and session cache updates always commit in the same order.
        write_lock: Mutex<()>,
    },
}

/// Secure storage for sensitive credentials
///
/// Uses the operating system's native credential storage in app binaries
/// (with a zeroizing per-session cache) and an isolated in-memory store in tests:
/// - Windows: Credential Manager
/// - macOS: Keychain
/// - Linux: Secret Service (GNOME Keyring, KWallet)
pub struct SecureStorage {
    backend: Backend,
}

fn keyring_guarded<T>(op: impl FnOnce() -> Result<T> + std::panic::UnwindSafe) -> Result<T> {
    match std::panic::catch_unwind(op) {
        Ok(result) => result,
        Err(_) => Err(AppError::KeyringError("Keyring unavailable".to_string())),
    }
}

fn entry(service: &str, key_name: &str) -> Result<Entry> {
    Entry::new(service, key_name)
        .map_err(|e| AppError::KeyringError(format!("Failed to create keyring entry: {}", e)))
}

fn read_entry(service: &str, key_name: &str) -> Result<Option<String>> {
    match entry(service, key_name)?.get_password() {
        Ok(password) => {
            info!("API key '{}' retrieved successfully", key_name);
            Ok(Some(password))
        }
        // Not an error - key just doesn't exist
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(keyring::Error::Ambiguous(_)) => {
            warn!("Multiple entries found for key '{}'", key_name);
            Err(AppError::Other("Ambiguous keyring entry".to_string()))
        }
        Err(e) => {
            error!("Failed to retrieve API key '{}': {}", key_name, e);
            Err(AppError::KeyringError(e.to_string()))
        }
    }
}

fn write_entry(service: &str, key_name: &str, api_key: &str) -> Result<()> {
    entry(service, key_name)?
        .set_password(api_key)
        .map_err(|e| {
            AppError::KeyringError(format!("Failed to store API key '{}': {}", key_name, e))
        })?;
    info!("API key '{}' stored securely", key_name);
    Ok(())
}

fn delete_entry(service: &str, key_name: &str) -> Result<()> {
    match entry(service, key_name)?.delete_credential() {
        Ok(()) => {
            info!("API key '{}' deleted", key_name);
            Ok(())
        }
        // Not an error - key already doesn't exist
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => {
            error!("Failed to delete API key '{}': {}", key_name, e);
            Err(AppError::KeyringError(e.to_string()))
        }
    }
}

fn get_cached_with(
    cache: &Mutex<SessionCache>,
    key_name: &str,
    loader: impl FnOnce(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let observed_generation = {
        let guard = lock_unpoisoned(cache);
        if let Some(cached) = guard.entries.get(key_name) {
            return Ok(cached.as_ref().map(|secret| (**secret).clone()));
        }
        guard.generation
    };

    let loaded = loader(key_name)?;
    let mut guard = lock_unpoisoned(cache);
    if guard.generation == observed_generation {
        guard.entries.insert(
            key_name.to_string(),
            loaded.as_ref().map(|secret| Zeroizing::new(secret.clone())),
        );
        return Ok(loaded);
    }
    // A concurrent `store` or `delete` committed while `loader` was running;
    // return the fresher cached entry if present and never poison the cache
    // with the stale `loaded` result.
    if let Some(cached) = guard.entries.get(key_name) {
        return Ok(cached.as_ref().map(|secret| (**secret).clone()));
    }
    Ok(loaded)
}

fn store_cached_with(
    cache: &Mutex<SessionCache>,
    write_lock: &Mutex<()>,
    key_name: &str,
    api_key: &str,
    writer: impl FnOnce(&str, &str) -> Result<()>,
) -> Result<()> {
    if api_key.is_empty() {
        return Err(AppError::InvalidInput(
            "API key cannot be empty".to_string(),
        ));
    }

    let _write = lock_unpoisoned(write_lock);
    let result = writer(key_name, api_key);
    let mut guard = lock_unpoisoned(cache);
    guard.generation = guard.generation.wrapping_add(1);
    match result {
        Ok(()) => {
            guard.entries.insert(
                key_name.to_string(),
                Some(Zeroizing::new(api_key.to_string())),
            );
            Ok(())
        }
        Err(err) => {
            guard.entries.remove(key_name);
            Err(err)
        }
    }
}

fn delete_cached_with(
    cache: &Mutex<SessionCache>,
    write_lock: &Mutex<()>,
    key_name: &str,
    deleter: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    let _write = lock_unpoisoned(write_lock);
    let result = deleter(key_name);
    let mut guard = lock_unpoisoned(cache);
    guard.generation = guard.generation.wrapping_add(1);
    match result {
        Ok(()) => {
            guard.entries.insert(key_name.to_string(), None);
            Ok(())
        }
        Err(err) => {
            // It may be gone from one of its two places: ask the keyring again.
            guard.entries.remove(key_name);
            Err(err)
        }
    }
}

impl SecureStorage {
    /// Create a new secure storage instance.
    ///
    /// Uses an isolated in-memory store in test binaries (`should_isolate_os_keyring()`),
    /// or the OS keyring with default service [`SERVICE_NAME`] in app binaries.
    pub fn new() -> Self {
        if should_isolate_os_keyring() {
            Self::in_memory()
        } else {
            Self::os_keyring()
        }
    }

    /// Create an isolated in-memory credential store (for tests).
    pub fn in_memory() -> Self {
        Self {
            backend: Backend::InMemory(Mutex::new(HashMap::new())),
        }
    }

    /// Create a storage instance backed by the real OS keyring ([`SERVICE_NAME`]).
    pub fn os_keyring() -> Self {
        Self::over(SERVICE_NAME.to_string(), Some(FORMER_SERVICE_NAME))
    }

    /// Create with a custom service name backed by the OS keyring.
    ///
    /// Useful for testing or isolating credentials
    pub fn with_service(service: String) -> Self {
        Self::over(service, None)
    }

    fn over(service: String, former_service: Option<&'static str>) -> Self {
        Self {
            backend: Backend::OsKeyring {
                service,
                former_service,
                cache: Mutex::new(SessionCache::default()),
                write_lock: Mutex::new(()),
            },
        }
    }

    /// Store an API key securely in the active backend.
    ///
    /// # Errors
    /// Returns error if:
    /// - `api_key` is empty
    /// - Keyring is not available (rare - usually indicates OS issue)
    /// - Permission denied
    /// - Storage is full (very rare)
    pub fn store_api_key(&self, key_name: &str, api_key: &str) -> Result<()> {
        if api_key.is_empty() {
            return Err(AppError::InvalidInput(
                "API key cannot be empty".to_string(),
            ));
        }

        match &self.backend {
            Backend::InMemory(store) => {
                lock_unpoisoned(store)
                    .insert(key_name.to_string(), Zeroizing::new(api_key.to_string()));
                info!("API key '{}' stored securely", key_name);
                Ok(())
            }
            Backend::OsKeyring {
                service,
                former_service,
                cache,
                write_lock,
            } => store_cached_with(cache, write_lock, key_name, api_key, |k, v| {
                keyring_guarded(|| {
                    write_entry(service, k, v)?;
                    if let Some(former) = former_service {
                        if let Err(error) = delete_entry(former, k) {
                            warn!(
                                %error,
                                key = k,
                                "Could not remove superseded Lattice keyring entry"
                            );
                        }
                    }
                    Ok(())
                })
            }),
        }
    }

    /// Retrieve an API key from the active backend (cached per session on OS keyring).
    pub fn get_api_key(&self, key_name: &str) -> Result<Option<String>> {
        match &self.backend {
            Backend::InMemory(store) => Ok(lock_unpoisoned(store)
                .get(key_name)
                .map(|secret| (**secret).clone())),
            Backend::OsKeyring {
                service,
                former_service,
                cache,
                ..
            } => get_cached_with(cache, key_name, |k| {
                keyring_guarded(|| match (read_entry(service, k)?, former_service) {
                    (None, Some(former)) => take_former_secret(
                        || read_entry(former, k),
                        |secret| write_entry(service, k, secret),
                        || delete_entry(former, k),
                    ),
                    (found, _) => Ok(found),
                })
            }),
        }
    }

    /// Delete an API key from the active backend.
    pub fn delete_api_key(&self, key_name: &str) -> Result<()> {
        match &self.backend {
            Backend::InMemory(store) => {
                lock_unpoisoned(store).remove(key_name);
                info!("API key '{}' deleted", key_name);
                Ok(())
            }
            Backend::OsKeyring {
                service,
                former_service,
                cache,
                write_lock,
            } => delete_cached_with(cache, write_lock, key_name, |k| {
                keyring_guarded(|| {
                    // Always delete the active Sourcework entry even if deleting
                    // the former Lattice entry is denied by the OS keychain ACL.
                    delete_both_secrets(
                        former_service.map(|former| move || delete_entry(former, k)),
                        || delete_entry(service, k),
                    )
                })
            }),
        }
    }

    /// Check if an API key exists
    ///
    /// Cheaper than get_api_key() if you only need to check existence
    pub fn has_api_key(&self, key_name: &str) -> Result<bool> {
        Ok(self.get_api_key(key_name)?.is_some())
    }

    /// List all stored credential names
    ///
    /// Note: This is platform-dependent and may not work on all systems.
    /// Returns empty vec on unsupported platforms.
    pub fn list_credential_names(&self) -> Vec<String> {
        // keyring crate doesn't provide a list API
        // This would require platform-specific code
        // For now, return known credential types
        vec![
            "anthropic_api_key".to_string(),
            "openai_api_key".to_string(),
            "google_api_key".to_string(),
            "database_password".to_string(),
        ]
    }
}

impl Default for SecureStorage {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires OS keyring access - may not be available in CI"]
    fn test_store_and_retrieve() {
        let storage = SecureStorage::with_service("com.sourcework.test".to_string());

        storage
            .store_api_key("test_key", "test_value_12345")
            .unwrap();

        // Retrieve it
        let retrieved = storage.get_api_key("test_key").unwrap();
        assert_eq!(retrieved, Some("test_value_12345".to_string()));

        storage.delete_api_key("test_key").unwrap();

        let after_delete = storage.get_api_key("test_key").unwrap();
        assert_eq!(after_delete, None);
    }

    #[test]
    #[ignore = "Requires OS keyring access - may not be available in CI"]
    fn test_has_api_key() {
        let storage = SecureStorage::with_service("com.sourcework.test".to_string());

        assert!(!storage.has_api_key("test_key2").unwrap());

        storage.store_api_key("test_key2", "value").unwrap();

        assert!(storage.has_api_key("test_key2").unwrap());

        storage.delete_api_key("test_key2").unwrap();
    }

    #[test]
    fn test_empty_key_rejected() {
        let storage = SecureStorage::new();

        let result = storage.store_api_key("test", "");
        assert!(result.is_err());
    }

    #[test]
    fn test_should_isolate_os_keyring_in_cargo_test() {
        assert!(should_isolate_os_keyring());
    }

    #[test]
    fn test_in_memory_isolation_crud_without_os_keyring() {
        let storage = SecureStorage::new();
        assert!(matches!(storage.backend, Backend::InMemory(_)));

        assert_eq!(storage.get_api_key("openai").unwrap(), None);
        assert!(!storage.has_api_key("openai").unwrap());

        storage.store_api_key("openai", "sk-test-123").unwrap();
        assert!(storage.has_api_key("openai").unwrap());
        assert_eq!(
            storage.get_api_key("openai").unwrap(),
            Some("sk-test-123".to_string())
        );

        assert!(storage.store_api_key("openai", "").is_err());
        assert_eq!(
            storage.get_api_key("openai").unwrap(),
            Some("sk-test-123".to_string())
        );

        storage.delete_api_key("openai").unwrap();
        assert!(!storage.has_api_key("openai").unwrap());
        assert_eq!(storage.get_api_key("openai").unwrap(), None);
    }

    #[test]
    fn test_os_keyring_session_cache_behavior() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let cache = Mutex::new(SessionCache::default());
        let write_lock = Mutex::new(());
        let loads = AtomicUsize::new(0);

        // Cache miss returning None caches absence and avoids a second loader call.
        let first = get_cached_with(&cache, "missing", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        })
        .unwrap();
        assert_eq!(first, None);
        let second = get_cached_with(&cache, "missing", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(Some("unexpected".to_string()))
        })
        .unwrap();
        assert_eq!(second, None);
        assert_eq!(loads.load(Ordering::SeqCst), 1);

        // Transient error is NOT cached, so a subsequent retry invokes the loader again.
        let err = get_cached_with(&cache, "transient", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Err(AppError::KeyringError("locked".to_string()))
        });
        assert!(err.is_err());
        let recovered = get_cached_with(&cache, "transient", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(Some("recovered-secret".to_string()))
        })
        .unwrap();
        assert_eq!(recovered, Some("recovered-secret".to_string()));
        assert_eq!(loads.load(Ordering::SeqCst), 3);

        // Cached Some is served without invoking the loader again.
        let cached_hit = get_cached_with(&cache, "transient", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        })
        .unwrap();
        assert_eq!(cached_hit, Some("recovered-secret".to_string()));
        assert_eq!(loads.load(Ordering::SeqCst), 3);

        // store_cached_with updates the cache immediately (and rejects empty keys).
        assert!(store_cached_with(&cache, &write_lock, "missing", "", |_, _| Ok(())).is_err());
        store_cached_with(&cache, &write_lock, "missing", "new-secret", |_, _| Ok(())).unwrap();
        let after_store = get_cached_with(&cache, "missing", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        })
        .unwrap();
        assert_eq!(after_store, Some("new-secret".to_string()));
        assert_eq!(loads.load(Ordering::SeqCst), 3);

        // delete_cached_with updates the cache to None immediately.
        delete_cached_with(&cache, &write_lock, "missing", |_| Ok(())).unwrap();
        let after_delete = get_cached_with(&cache, "missing", |_| {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(Some("stale".to_string()))
        })
        .unwrap();
        assert_eq!(after_delete, None);
        assert_eq!(loads.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn test_aba_slow_get_returning_none_cannot_poison_concurrent_store() {
        use std::sync::Arc;

        let cache = Arc::new(Mutex::new(SessionCache::default()));
        let write_lock = Arc::new(Mutex::new(()));
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();

        // Thread 1 starts a slow `get` on "openai" that observes generation 0
        // and returns `None` from the OS keyring.
        let cache_for_get = Arc::clone(&cache);
        let getter = std::thread::spawn(move || {
            get_cached_with(&cache_for_get, "openai", |_| {
                entered_tx.send(()).unwrap();
                resume_rx.recv().unwrap();
                Ok(None)
            })
        });

        // Wait until the slow `get` has dropped the cache lock and entered IPC.
        entered_rx.recv().unwrap();

        // Thread 2 stores `"sk-new"` while the slow `get` is mid-IPC.
        store_cached_with(&cache, &write_lock, "openai", "sk-new", |_, _| Ok(())).unwrap();

        // Allow the slow `get` to finish returning `None`.
        resume_tx.send(()).unwrap();
        let get_result = getter.join().unwrap().unwrap();
        assert_eq!(
            get_result.as_deref(),
            Some("sk-new"),
            "slow get sees fresher cached entry after generation bump"
        );

        // Subsequent reads MUST still see `"sk-new"` (no ABA cache poisoning).
        let subsequent = get_cached_with(&cache, "openai", |_| {
            panic!("cache must stay populated with sk-new")
        })
        .unwrap();
        assert_eq!(subsequent.as_deref(), Some("sk-new"));
    }
}
