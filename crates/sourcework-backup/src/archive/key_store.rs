//! Where the long-lived backup master key lives on this device.
//!
//! The OS keyring is the primary home (macOS Keychain, Windows Credential
//! Manager, Linux Secret Service). Headless Linux boxes, locked keyrings and
//! CI containers do not have one, and a backup feature that refuses to run
//! there is a backup feature that silently protects nobody — so there is a
//! `0600` file fallback at `<app_data_dir>/backup/master.key`.
//!
//! An older key can be left behind in either place: a keyring that refused the
//! newest one, or a file from before the keyring worked. So the envelope being
//! opened says which key is meant, not where the key was found.
//!
//! Losing this key is survivable: every archive header carries the wrapped
//! key, so the passphrase or the 24-word recovery code can always get it back.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use zeroize::Zeroize;

use super::crypto::{self, MasterKey};
use super::format::{ArchiveError, KeyEnvelope};
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::fs::roots::APP_ID;
use sourcework_core::shared::runtime::lock_unpoisoned;
use sourcework_core::shared::security::{
    delete_both_secrets, should_isolate_os_keyring_in_test, take_former_secret,
};

/// Keyring service name. Distinct from the credentials adapter's service so
/// "forget my API keys" can never take the backup key with it.
pub const KEYRING_SERVICE: &str = APP_ID;
const FORMER_KEYRING_SERVICE: &str = "tech.lattice.app";
/// Keyring account/user name.
pub const KEYRING_USER: &str = "backup-master-key";
/// File fallback name under `<app_data_dir>/backup/`.
pub const KEY_FILE_NAME: &str = "master.key";

// global-state: the warning is about this machine's keyring, so it is said
// once per process however many key stores are built.
static FALLBACK_WARNED: Once = Once::new();

fn warn_fallback_once(reason: &str) {
    FALLBACK_WARNED.call_once(|| {
        tracing::warn!(
            reason,
            "OS keyring unavailable; the backup master key will be stored in a 0600 file \
             under the app data directory instead"
        );
    });
}

fn clone_master_key(key: &MasterKey) -> MasterKey {
    MasterKey::from_bytes(*key.as_bytes())
}

/// Internal abstraction over the OS keyring so fallback
/// transitions can be exhaustively tested without touching the host keychain.
trait KeyringBackend: Send + Sync {
    fn get(&self) -> Result<Option<String>, keyring::Error>;
    fn set(&self, value: &str) -> Result<(), keyring::Error>;
    fn delete(&self) -> Result<(), keyring::Error>;
}

struct OsKeyringBackend {
    service: String,
    /// What `service` was called while the app was Lattice.
    former_service: Option<&'static str>,
}

fn read_entry(service: &str) -> Result<Option<String>, keyring::Error> {
    match keyring::Entry::new(service, KEYRING_USER)?.get_password() {
        Ok(encoded) => Ok(Some(encoded)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err),
    }
}

fn delete_entry(service: &str) -> Result<(), keyring::Error> {
    match keyring::Entry::new(service, KEYRING_USER)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err),
    }
}

impl KeyringBackend for OsKeyringBackend {
    fn get(&self) -> Result<Option<String>, keyring::Error> {
        match (read_entry(&self.service)?, self.former_service) {
            (None, Some(former)) => take_former_secret(
                || read_entry(former),
                |encoded| self.set(encoded),
                || delete_entry(former),
            ),
            (found, _) => Ok(found),
        }
    }

    fn set(&self, value: &str) -> Result<(), keyring::Error> {
        keyring::Entry::new(&self.service, KEYRING_USER)?.set_password(value)?;
        if let Some(former) = self.former_service {
            if let Err(error) = delete_entry(former) {
                tracing::warn!(%error, "Could not remove superseded Lattice backup keyring entry");
            }
        }
        Ok(())
    }

    fn delete(&self) -> Result<(), keyring::Error> {
        // Always delete the active Sourcework entry even if deleting the
        // former Lattice entry is denied by the OS keychain ACL.
        delete_both_secrets(
            self.former_service
                .map(|former| move || delete_entry(former)),
            || delete_entry(&self.service),
        )
    }
}

struct CachedKeys {
    keys: Vec<MasterKey>,
    /// Whether every configured backing store (file and OS keyring, if enabled)
    /// was readable when this snapshot was collected. When `false`, hits on
    /// already-loaded keys return immediately without re-prompting the OS
    /// keyring, while misses re-read so a newly unlocked keyring can still be
    /// discovered.
    complete: bool,
}

#[derive(Default)]
struct CachedState {
    /// Monotonically bumped on every `store` and `clear` so a concurrent
    /// `key_for` miss can never install stale keys over a fresher write.
    generation: u64,
    entry: Option<CachedKeys>,
}

/// Loads, stores and clears the backup master key. Deliberately not a trait:
/// there is exactly one implementation and the fallback is part of it.
pub struct MasterKeyStore {
    app_data_dir: PathBuf,
    /// `None` keeps the key in the file alone, as tests do.
    keyring: Option<Box<dyn KeyringBackend>>,
    /// Serializes backing-store mutations (`store`, `clear`) and cache-miss
    /// refreshes so OS keyring / fallback file state and `cached` stay aligned.
    op_lock: Mutex<()>,
    /// Every key found on this device, or `None` before they have been read.
    cached: Mutex<CachedState>,
}

impl MasterKeyStore {
    pub fn new(app_data_dir: PathBuf) -> Self {
        let use_keyring = !should_isolate_os_keyring_in_test(cfg!(test));
        Self::over(
            use_keyring.then(|| OsKeyringBackend {
                service: KEYRING_SERVICE.to_string(),
                former_service: Some(FORMER_KEYRING_SERVICE),
            }),
            app_data_dir,
        )
    }

    /// Escape hatch for tests: a bogus service name, or the keyring disabled
    /// entirely, exercises the file fallback without touching the user's
    /// real keychain.
    pub fn with_service(service: String, app_data_dir: PathBuf, use_keyring: bool) -> Self {
        Self::over(
            use_keyring.then_some(OsKeyringBackend {
                service,
                former_service: None,
            }),
            app_data_dir,
        )
    }

    fn over(keyring: Option<OsKeyringBackend>, app_data_dir: PathBuf) -> Self {
        let keyring = keyring.map(|backend| Box::new(backend) as Box<dyn KeyringBackend>);
        Self {
            app_data_dir,
            keyring,
            op_lock: Mutex::new(()),
            cached: Mutex::new(CachedState::default()),
        }
    }

    #[cfg(test)]
    fn with_backend(app_data_dir: PathBuf, backend: Box<dyn KeyringBackend>) -> Self {
        Self {
            app_data_dir,
            keyring: Some(backend),
            op_lock: Mutex::new(()),
            cached: Mutex::new(CachedState::default()),
        }
    }

    /// `<app_data_dir>/backup/master.key`.
    pub fn fallback_path(&self) -> PathBuf {
        self.app_data_dir
            .join(super::config::BACKUP_STATE_DIR)
            .join(KEY_FILE_NAME)
    }

    /// This device's key for `envelope`, wherever it is kept, or none.
    ///
    /// The keys are read once per instance: macOS may ask the user for each
    /// read of the keychain. When a store was unreadable (such as a locked
    /// keyring), already-loaded keys remain cached for hits while misses
    /// re-read until every store has been inspected.
    pub fn key_for(&self, envelope: &KeyEnvelope) -> Result<Option<MasterKey>, ArchiveError> {
        {
            let cached = lock_unpoisoned(&self.cached);
            if let Some(entry) = cached.entry.as_ref() {
                if let Some(found) = matching(&entry.keys, envelope)? {
                    return Ok(Some(found));
                }
                if entry.complete {
                    return Ok(None);
                }
            }
        }

        let _op = lock_unpoisoned(&self.op_lock);
        let observed_generation = {
            let cached = lock_unpoisoned(&self.cached);
            if let Some(entry) = cached.entry.as_ref() {
                if let Some(found) = matching(&entry.keys, envelope)? {
                    return Ok(Some(found));
                }
                if entry.complete {
                    return Ok(None);
                }
            }
            cached.generation
        };

        let mut keys = Vec::new();
        let mut all_read = true;
        let mut file_error = None;
        match self.load_from_file() {
            Ok(key) => push_unique_key(&mut keys, key),
            Err(err) => {
                all_read = false;
                file_error = Some(err);
            }
        }
        match self.load_from_keyring() {
            Ok(key) => push_unique_key(&mut keys, key),
            Err(err) => {
                all_read = false;
                warn_fallback_once(&err.to_string());
            }
        }

        let mut cached = lock_unpoisoned(&self.cached);
        // Preserve any previously loaded keys that came from a store which
        // failed on this re-read, deduping by key bytes.
        if let Some(previous) = cached.entry.as_ref() {
            for key in &previous.keys {
                push_unique_key(&mut keys, Some(clone_master_key(key)));
            }
        }

        let found = matching(&keys, envelope)?;
        // A keyring that is locked now may hold another key once it is unlocked.
        if cached.generation == observed_generation
            && (all_read || found.is_some() || !keys.is_empty())
        {
            cached.entry = Some(CachedKeys {
                keys,
                complete: all_read,
            });
        }
        match (found, file_error) {
            (None, Some(err)) => Err(err),
            (found, _) => Ok(found),
        }
    }

    /// Write to the keyring, or to `master.key` when the keyring will not take
    /// the key.
    pub fn store(&self, key: &MasterKey) -> Result<(), ArchiveError> {
        let _op = lock_unpoisoned(&self.op_lock);
        let mut encoded = BASE64_STANDARD.encode(key.as_bytes());
        let (result, complete) = match self.keyring.as_ref().map(|backend| backend.set(&encoded)) {
            Some(Ok(())) => {
                let removed = match self.remove_fallback_file() {
                    Ok(()) => true,
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "stored the backup key in the OS keyring, but an older master.key \
                             could not be removed"
                        );
                        false
                    }
                };
                (Ok(()), removed)
            }
            Some(Err(err)) => {
                warn_fallback_once(&err.to_string());
                // The keyring refused the write, so an older key may still live
                // there alongside the new fallback file.
                (self.store_in_file(&encoded), false)
            }
            None => (self.store_in_file(&encoded), true),
        };
        encoded.zeroize();
        // After a failure the next read finds what is actually there.
        let mut cached = lock_unpoisoned(&self.cached);
        cached.generation = cached.generation.wrapping_add(1);
        cached.entry = result.is_ok().then(|| CachedKeys {
            keys: vec![clone_master_key(key)],
            complete,
        });
        result
    }

    /// Remove the key from both homes. Missing entries are not an error.
    pub fn clear(&self) -> Result<(), ArchiveError> {
        let _op = lock_unpoisoned(&self.op_lock);
        let mut keyring_cleared = true;
        if let Some(backend) = self.keyring.as_ref() {
            match backend.delete() {
                Ok(()) => {}
                Err(err) if matches!(err, keyring::Error::NoStorageAccess(_)) => {
                    warn_fallback_once(&err.to_string());
                }
                Err(err) => {
                    keyring_cleared = false;
                    warn_fallback_once(&err.to_string());
                }
            }
        }
        let file_result = self.remove_fallback_file();
        let mut cached = lock_unpoisoned(&self.cached);
        cached.generation = cached.generation.wrapping_add(1);
        if file_result.is_ok() {
            cached.entry = keyring_cleared.then(|| CachedKeys {
                keys: Vec::new(),
                complete: true,
            });
        } else {
            cached.entry = None;
        }
        file_result
    }

    fn remove_fallback_file(&self) -> Result<(), ArchiveError> {
        match std::fs::remove_file(self.fallback_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(ArchiveError::Io(e)),
        }
    }

    fn load_from_keyring(&self) -> Result<Option<MasterKey>, AppError> {
        let Some(backend) = self.keyring.as_ref() else {
            return Ok(None);
        };
        match backend.get().map_err(keyring_error)? {
            Some(mut encoded) => {
                let decoded = decode_key(&encoded)
                    .map(Some)
                    .map_err(|e| AppError::InvalidData(e.to_string()));
                encoded.zeroize();
                decoded
            }
            None => Ok(None),
        }
    }

    fn load_from_file(&self) -> Result<Option<MasterKey>, ArchiveError> {
        let path = self.fallback_path();
        // repository-barrier-allow: the key file itself is the resource.
        let mut encoded = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(ArchiveError::Io(e)),
        };
        let decoded = decode_key(encoded.trim()).map(Some);
        encoded.zeroize();
        decoded
    }

    fn store_in_file(&self, encoded: &str) -> Result<(), ArchiveError> {
        let path = self.fallback_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_secret_file_atomic(&path, encoded.as_bytes())?;
        Ok(())
    }
}

/// Atomically writes secret key bytes via a unique temp file, `sync_all`, and
/// rename on all platforms. On Unix the temp file is created with mode `0o600`
/// from birth (no world-readable window); Windows inherits the per-user ACL of
/// `app_data_dir`.
fn write_secret_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), ArchiveError> {
    use std::io::Write;

    let parent = path
        .parent()
        .ok_or_else(|| ArchiveError::Other("key store path has no parent directory".to_string()))?;
    let tmp_name = format!(".master.key.{}.tmp", uuid::Uuid::new_v4());
    let tmp_path = parent.join(tmp_name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp_path)?;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ArchiveError::Io(err));
    }
    drop(file);
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ArchiveError::Io(err));
    }
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn push_unique_key(keys: &mut Vec<MasterKey>, candidate: Option<MasterKey>) {
    if let Some(key) = candidate {
        if !keys
            .iter()
            .any(|existing| existing.as_bytes() == key.as_bytes())
        {
            keys.push(key);
        }
    }
}

fn matching(keys: &[MasterKey], envelope: &KeyEnvelope) -> Result<Option<MasterKey>, ArchiveError> {
    for key in keys {
        if crypto::kcv_matches(envelope, key)? {
            return Ok(Some(clone_master_key(key)));
        }
    }
    Ok(None)
}

fn keyring_error(err: keyring::Error) -> AppError {
    AppError::KeyringError(err.to_string())
}

fn decode_key(encoded: &str) -> Result<MasterKey, ArchiveError> {
    let mut bytes = BASE64_STANDARD
        .decode(encoded.trim())
        .map_err(|e| ArchiveError::Other(format!("stored backup key is not valid base64: {e}")))?;
    let len = bytes.len();
    let array: [u8; 32] = match bytes.as_slice().try_into() {
        Ok(array) => array,
        Err(_) => {
            bytes.zeroize();
            return Err(ArchiveError::Other(format!(
                "stored backup key is {len} bytes, expected 32"
            )));
        }
    };
    bytes.zeroize();
    Ok(MasterKey::from_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_only_store(dir: &Path) -> MasterKeyStore {
        MasterKeyStore::with_service(
            "tech.sourcework.test.invalid".to_string(),
            dir.to_path_buf(),
            false,
        )
    }

    fn envelope_of(key: &MasterKey) -> KeyEnvelope {
        crypto::build_envelope(
            key,
            None,
            &crypto::RecoveryCode::generate().unwrap(),
            crypto::Argon2Params::for_tests(),
        )
        .unwrap()
    }

    /// Whether a freshly started app would find `key` here.
    fn holds(store: &MasterKeyStore, key: &MasterKey) -> bool {
        *lock_unpoisoned(&store.cached) = CachedState::default();
        finds(store, key)
    }

    fn finds(store: &MasterKeyStore, key: &MasterKey) -> bool {
        store
            .key_for(&envelope_of(key))
            .unwrap()
            .is_some_and(|found| found.as_bytes() == key.as_bytes())
    }

    fn write_fallback(store: &MasterKeyStore, text: &str) {
        std::fs::create_dir_all(store.fallback_path().parent().unwrap()).unwrap();
        std::fs::write(store.fallback_path(), text).unwrap();
    }

    #[test]
    fn file_fallback_round_trips_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        let key = MasterKey::from_bytes([7u8; 32]);
        assert!(!finds(&store, &key));

        store.store(&key).unwrap();

        assert!(store.fallback_path().exists());
        assert!(holds(&store, &key));
        assert!(!finds(&store, &MasterKey::from_bytes([8u8; 32])));
    }

    #[test]
    fn file_fallback_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        store.store(&MasterKey::from_bytes([1u8; 32])).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store.fallback_path())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "master.key must be 0600");
        }
    }

    #[test]
    fn clear_removes_the_file_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        let key = MasterKey::from_bytes([2u8; 32]);
        store.store(&key).unwrap();

        store.clear().unwrap();
        assert!(!store.fallback_path().exists());
        assert!(!finds(&store, &key));
        store.clear().unwrap();
    }

    #[test]
    fn a_truncated_key_file_is_reported_not_silently_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        write_fallback(&store, &BASE64_STANDARD.encode([9u8; 16]));

        let envelope = envelope_of(&MasterKey::from_bytes([9u8; 32]));
        let err = store.key_for(&envelope).err().unwrap().to_string();
        assert!(err.contains("expected 32"), "unexpected error: {err}");
    }

    #[test]
    fn a_non_base64_key_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        write_fallback(&store, "not base64 at all!!!");

        let envelope = envelope_of(&MasterKey::from_bytes([1u8; 32]));
        assert!(store.key_for(&envelope).is_err());
    }

    #[test]
    fn new_isolates_from_os_keyring_in_tests() {
        let dir = tempfile::tempdir().unwrap();
        let store = MasterKeyStore::new(dir.path().to_path_buf());
        assert!(store.keyring.is_none());

        let key = MasterKey::from_bytes([5u8; 32]);
        store.store(&key).unwrap();
        assert!(store.fallback_path().exists());
        assert!(holds(&store, &key));
    }

    #[test]
    fn the_keys_are_read_once_until_store_or_clear_changes_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = file_only_store(dir.path());
        let unseen = MasterKey::from_bytes([3u8; 32]);
        assert!(!finds(&store, &unseen));

        // Written behind the store's back, so not looked for again.
        write_fallback(&store, &BASE64_STANDARD.encode(unseen.as_bytes()));
        assert!(!finds(&store, &unseen));

        let key = MasterKey::from_bytes([4u8; 32]);
        store.store(&key).unwrap();
        std::fs::remove_file(store.fallback_path()).unwrap();
        assert!(finds(&store, &key));

        store.clear().unwrap();
        assert!(!finds(&store, &key));
    }

    #[derive(Clone, Copy)]
    enum FailMode {
        None,
        Platform,
        NoStorageAccess,
    }

    struct MockKeyringState {
        value: Option<String>,
        fail_get: FailMode,
        fail_set: FailMode,
        fail_delete: FailMode,
        get_calls: usize,
    }

    struct MockKeyring {
        state: std::sync::Arc<Mutex<MockKeyringState>>,
    }

    impl MockKeyring {
        fn new(initial: Option<String>) -> (Self, std::sync::Arc<Mutex<MockKeyringState>>) {
            let state = std::sync::Arc::new(Mutex::new(MockKeyringState {
                value: initial,
                fail_get: FailMode::None,
                fail_set: FailMode::None,
                fail_delete: FailMode::None,
                get_calls: 0,
            }));
            (
                Self {
                    state: std::sync::Arc::clone(&state),
                },
                state,
            )
        }

        fn make_err(mode: FailMode, msg: &str) -> Option<keyring::Error> {
            match mode {
                FailMode::None => None,
                FailMode::Platform => Some(keyring::Error::PlatformFailure(
                    std::io::Error::other(msg).into(),
                )),
                FailMode::NoStorageAccess => Some(keyring::Error::NoStorageAccess(
                    std::io::Error::other(msg).into(),
                )),
            }
        }
    }

    impl KeyringBackend for MockKeyring {
        fn get(&self) -> Result<Option<String>, keyring::Error> {
            let mut guard = lock_unpoisoned(&self.state);
            guard.get_calls += 1;
            if let Some(err) = Self::make_err(guard.fail_get, "mock get failed") {
                return Err(err);
            }
            Ok(guard.value.clone())
        }

        fn set(&self, value: &str) -> Result<(), keyring::Error> {
            let mut guard = lock_unpoisoned(&self.state);
            if let Some(err) = Self::make_err(guard.fail_set, "mock set failed") {
                return Err(err);
            }
            guard.value = Some(value.to_owned());
            Ok(())
        }

        fn delete(&self) -> Result<(), keyring::Error> {
            let mut guard = lock_unpoisoned(&self.state);
            if let Some(err) = Self::make_err(guard.fail_delete, "mock delete failed") {
                return Err(err);
            }
            guard.value = None;
            Ok(())
        }
    }

    #[test]
    fn keyring_store_removes_stale_fallback_file() {
        let dir = tempfile::tempdir().unwrap();
        let (backend, _state) = MockKeyring::new(None);
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        write_fallback(&store, &BASE64_STANDARD.encode([1u8; 32]));

        let key = MasterKey::from_bytes([2u8; 32]);
        store.store(&key).unwrap();

        assert!(!store.fallback_path().exists());
        assert!(holds(&store, &key));
    }

    #[test]
    fn a_keyring_that_answers_nothing_still_stores_loads_and_clears() {
        // Linux without a Secret Service answers with either error.
        for mode in [FailMode::Platform, FailMode::NoStorageAccess] {
            let dir = tempfile::tempdir().unwrap();
            let (backend, state) = MockKeyring::new(None);
            {
                let mut guard = lock_unpoisoned(&state);
                guard.fail_get = mode;
                guard.fail_set = mode;
                guard.fail_delete = mode;
            }
            let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));

            for byte in [11u8, 22] {
                let key = MasterKey::from_bytes([byte; 32]);
                store.store(&key).unwrap();
                assert!(holds(&store, &key));
            }

            store.clear().unwrap();
            assert!(!holds(&store, &MasterKey::from_bytes([22u8; 32])));
        }
    }

    #[test]
    fn the_envelope_picks_between_the_file_and_the_keyring() {
        let dir = tempfile::tempdir().unwrap();
        let in_keyring = MasterKey::from_bytes([1u8; 32]);
        let in_file = MasterKey::from_bytes([2u8; 32]);
        let (backend, _state) =
            MockKeyring::new(Some(BASE64_STANDARD.encode(in_keyring.as_bytes())));
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        write_fallback(&store, &BASE64_STANDARD.encode(in_file.as_bytes()));

        assert!(holds(&store, &in_keyring));
        assert!(finds(&store, &in_file));
        assert!(!finds(&store, &MasterKey::from_bytes([3u8; 32])));
    }

    #[test]
    fn a_key_the_keyring_refused_is_found_beside_the_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let old = MasterKey::from_bytes([1u8; 32]);
        let (backend, state) = MockKeyring::new(Some(BASE64_STANDARD.encode(old.as_bytes())));
        lock_unpoisoned(&state).fail_set = FailMode::Platform;
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));

        let new = MasterKey::from_bytes([2u8; 32]);
        store.store(&new).unwrap();

        assert!(holds(&store, &new));
    }

    #[test]
    fn a_corrupt_file_only_matters_when_the_keyring_lacks_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let in_keyring = MasterKey::from_bytes([1u8; 32]);
        let (backend, _state) =
            MockKeyring::new(Some(BASE64_STANDARD.encode(in_keyring.as_bytes())));
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        write_fallback(&store, "not base64 at all!!!");

        let other = envelope_of(&MasterKey::from_bytes([2u8; 32]));
        assert!(store.key_for(&other).is_err());
        assert!(finds(&store, &in_keyring));
    }

    #[test]
    fn a_locked_keyring_is_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let key = MasterKey::from_bytes([1u8; 32]);
        let (backend, state) = MockKeyring::new(Some(BASE64_STANDARD.encode(key.as_bytes())));
        lock_unpoisoned(&state).fail_get = FailMode::NoStorageAccess;
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        assert!(!finds(&store, &key));

        lock_unpoisoned(&state).fail_get = FailMode::None;

        assert!(finds(&store, &key));
    }

    #[test]
    fn partial_cache_from_locked_keyring_discovers_keyring_key_after_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let key_a = MasterKey::from_bytes([10u8; 32]);
        let key_b = MasterKey::from_bytes([20u8; 32]);
        let key_c = MasterKey::from_bytes([30u8; 32]);
        let env_a = envelope_of(&key_a);
        let env_b = envelope_of(&key_b);
        let env_c = envelope_of(&key_c);

        let (backend, state) = MockKeyring::new(Some(BASE64_STANDARD.encode(key_b.as_bytes())));
        lock_unpoisoned(&state).fail_get = FailMode::NoStorageAccess;
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        write_fallback(&store, &BASE64_STANDARD.encode(key_a.as_bytes()));

        // Key A comes from master.key while the keyring is locked (partial cache).
        assert_eq!(
            store
                .key_for(&env_a)
                .unwrap()
                .map(|found| *found.as_bytes()),
            Some(*key_a.as_bytes())
        );
        assert_eq!(lock_unpoisoned(&state).get_calls, 1);

        // Repeat lookup for Key A hits the partial cache with zero extra keyring calls.
        assert_eq!(
            store
                .key_for(&env_a)
                .unwrap()
                .map(|found| *found.as_bytes()),
            Some(*key_a.as_bytes())
        );
        assert_eq!(lock_unpoisoned(&state).get_calls, 1);

        // Once the keyring unlocks, a miss on the incomplete cache re-reads and finds Key B.
        lock_unpoisoned(&state).fail_get = FailMode::None;
        assert_eq!(
            store
                .key_for(&env_b)
                .unwrap()
                .map(|found| *found.as_bytes()),
            Some(*key_b.as_bytes())
        );
        assert_eq!(lock_unpoisoned(&state).get_calls, 2);

        // Now complete == true with both keys merged: hits and misses make no extra keyring calls.
        assert_eq!(
            store
                .key_for(&env_a)
                .unwrap()
                .map(|found| *found.as_bytes()),
            Some(*key_a.as_bytes())
        );
        assert_eq!(
            store
                .key_for(&env_b)
                .unwrap()
                .map(|found| *found.as_bytes()),
            Some(*key_b.as_bytes())
        );
        assert!(store.key_for(&env_c).unwrap().is_none());
        assert_eq!(lock_unpoisoned(&state).get_calls, 2);
    }

    #[test]
    fn an_older_file_that_cannot_be_removed_does_not_hide_the_new_key() {
        let dir = tempfile::tempdir().unwrap();
        let (backend, _state) = MockKeyring::new(None);
        let store = MasterKeyStore::with_backend(dir.path().to_path_buf(), Box::new(backend));
        // A folder that is not empty: `remove_file` fails on every platform.
        std::fs::create_dir_all(store.fallback_path().join("blocker")).unwrap();

        let key = MasterKey::from_bytes([2u8; 32]);
        store.store(&key).unwrap();

        assert!(holds(&store, &key));
    }

    #[test]
    fn concurrent_key_for_and_store_stay_consistent() {
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        let (backend, _state) = MockKeyring::new(None);
        let store = Arc::new(MasterKeyStore::with_backend(
            dir.path().to_path_buf(),
            Box::new(backend),
        ));
        let key_new = MasterKey::from_bytes([7u8; 32]);
        let env_new = envelope_of(&key_new);

        let reader_store = Arc::clone(&store);
        let writer_store = Arc::clone(&store);
        let env_clone = env_new.clone();

        let writer = std::thread::spawn(move || {
            writer_store
                .store(&MasterKey::from_bytes([7u8; 32]))
                .unwrap();
        });
        let reader = std::thread::spawn(move || {
            let _ = reader_store.key_for(&env_clone).unwrap();
        });
        writer.join().unwrap();
        reader.join().unwrap();

        // Regardless of interleaving, after both complete the newly stored key
        // must be visible (never poisoned by an earlier empty read).
        assert_eq!(
            store.key_for(&env_new).unwrap().map(|k| *k.as_bytes()),
            Some(*key_new.as_bytes())
        );
    }
}
