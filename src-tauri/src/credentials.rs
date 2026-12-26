//! Provider credential backend selection and safe status reporting.
use crate::credential_vault::{atomic_write, Vault};
use serde::Serialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

trait KeyringAccess: Send + Sync {
    fn get(&self, id: &str) -> keyring::Result<String>;
    fn set(&self, id: &str, value: &str) -> keyring::Result<()>;
    fn delete(&self, id: &str) -> keyring::Result<()>;
}
struct OsKeyring {
    service: String,
}
impl KeyringAccess for OsKeyring {
    fn get(&self, id: &str) -> keyring::Result<String> {
        keyring::Entry::new(&self.service, id)?.get_password()
    }
    fn set(&self, id: &str, value: &str) -> keyring::Result<()> {
        keyring::Entry::new(&self.service, id)?.set_password(value)
    }
    fn delete(&self, id: &str) -> keyring::Result<()> {
        keyring::Entry::new(&self.service, id)?.delete_credential()
    }
}
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Backend {
    Keyring,
    Vault,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatus {
    pub backend: &'static str,
    pub state: &'static str,
    pub read_verified: bool,
    pub write_verified: bool,
    pub checked_at: Option<String>,
    pub detail: Option<&'static str>,
    pub vault_exists: bool,
}

struct Inner {
    backend: Backend,
    vault: Option<Vault>,
    status: StorageStatus,
}
pub struct CredentialManager {
    keyring: Arc<dyn KeyringAccess>,
    profile: String,
    directory: PathBuf,
    inner: Mutex<Inner>,
    cached_status: Mutex<StorageStatus>,
}

fn read_selection(path: &Path) -> Result<String, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(path)
        .map_err(|_| "Could not read credential storage selection.")?;
    if !file
        .metadata()
        .map_err(|_| "Could not inspect credential storage selection.")?
        .file_type()
        .is_file()
    {
        return Err("Credential storage selection is not a regular file.".into());
    }
    let mut value = String::new();
    file.take(33)
        .read_to_string(&mut value)
        .map_err(|_| "Could not read credential storage selection.")?;
    Ok(value)
}

fn keyring_error(error: keyring::Error) -> &'static str {
    match error {
        keyring::Error::NoStorageAccess(_) => "accessDenied",
        _ => "unavailable",
    }
}
fn message(state: &str) -> &'static str {
    match state {
        "locked" => "Credential storage is locked. Unlock it in Agenthub.",
        "accessDenied" => {
            "The OS keyring could not be accessed. It may be locked or access may be denied."
        }
        _ => "Credential storage is unavailable. Check the credential storage status in Agenthub.",
    }
}
impl CredentialManager {
    pub fn new(service: String, profile: String, directory: &Path) -> Result<Self, String> {
        Self::with_keyring(Arc::new(OsKeyring { service }), profile, directory)
    }
    fn with_keyring(
        keyring: Arc<dyn KeyringAccess>,
        profile: String,
        directory: &Path,
    ) -> Result<Self, String> {
        let selection = directory.join("credential-backend");
        let backend = match std::fs::symlink_metadata(&selection) {
            Ok(m) if m.file_type().is_file() => match read_selection(&selection)?.as_str() {
                "osKeyring\n" => Backend::Keyring,
                "localVault\n" => Backend::Vault,
                _ => {
                    return Err(
                        "Invalid credential storage selection; restore the profile settings."
                            .into(),
                    )
                }
            },
            Ok(_) => return Err("Credential storage selection is not a regular file.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Backend::Keyring,
            Err(_) => return Err("Could not inspect credential storage selection.".into()),
        };
        let exists = directory.join("credentials.vault").exists();
        let state = if backend == Backend::Vault {
            "locked"
        } else {
            "unknown"
        };
        let status = StorageStatus {
            backend: if backend == Backend::Vault {
                "localVault"
            } else {
                "osKeyring"
            },
            state,
            read_verified: false,
            write_verified: false,
            checked_at: None,
            detail: None,
            vault_exists: exists,
        };
        Ok(Self {
            keyring,
            profile,
            directory: directory.to_owned(),
            inner: Mutex::new(Inner {
                backend,
                vault: None,
                status: status.clone(),
            }),
            cached_status: Mutex::new(status),
        })
    }
    fn vault_path(&self) -> PathBuf {
        self.directory.join("credentials.vault")
    }
    fn mark(&self, inner: &mut Inner, state: &'static str, read: bool, write: bool) {
        inner.status.state = state;
        inner.status.read_verified = read;
        inner.status.write_verified = write;
        inner.status.checked_at = Some(chrono::Utc::now().to_rfc3339());
        inner.status.detail = if state == "available" {
            None
        } else {
            Some(message(state))
        };
        *self.cached_status.lock().unwrap() = inner.status.clone();
    }
    pub fn status(&self) -> StorageStatus {
        self.cached_status.lock().unwrap().clone()
    }
    pub fn get(&self, id: &str) -> Result<Option<String>, String> {
        let mut inner = self.inner.lock().unwrap();
        match inner.backend {
            Backend::Vault => inner
                .vault
                .as_ref()
                .map(|vault| vault.get(id))
                .ok_or_else(|| message("locked").into()),
            Backend::Keyring => {
                let result = self.keyring.get(id);
                match result {
                    Ok(value) => {
                        let w = inner.status.write_verified;
                        self.mark(&mut inner, "available", true, w);
                        Ok(Some(value))
                    }
                    Err(keyring::Error::NoEntry) => {
                        let w = inner.status.write_verified;
                        self.mark(&mut inner, "available", true, w);
                        Ok(None)
                    }
                    Err(error) => {
                        let state = keyring_error(error);
                        self.mark(&mut inner, state, false, false);
                        Err(message(state).into())
                    }
                }
            }
        }
    }
    pub fn set(&self, id: &str, value: &str) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        match inner.backend {
            Backend::Vault => inner.vault.as_mut().ok_or(message("locked"))?.set(
                &self.vault_path(),
                &self.profile,
                id,
                Some(value),
            ),
            Backend::Keyring => match self.keyring.set(id, value) {
                Ok(()) => {
                    let r = inner.status.read_verified;
                    self.mark(&mut inner, "available", r, true);
                    Ok(())
                }
                Err(error) => {
                    let state = keyring_error(error);
                    self.mark(&mut inner, state, false, false);
                    Err(message(state).into())
                }
            },
        }
    }
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        match inner.backend {
            Backend::Vault => inner.vault.as_mut().ok_or(message("locked"))?.set(
                &self.vault_path(),
                &self.profile,
                id,
                None,
            ),
            Backend::Keyring => match self.keyring.delete(id) {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => {
                    let state = keyring_error(error);
                    self.mark(&mut inner, state, false, false);
                    Err(message(state).into())
                }
            },
        }
    }
    pub fn verify(&self) -> Result<StorageStatus, String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.backend != Backend::Keyring {
            return Err("The OS keyring is not the selected storage backend.".into());
        }
        let id = format!("agenthub-diagnostic-{}", uuid::Uuid::new_v4());
        let value = Zeroizing::new(uuid::Uuid::new_v4().to_string());
        let result = (|| {
            if let Err(error) = self.keyring.set(&id, &value) {
                // A failed write may still have created an entry.
                let _ = self.keyring.delete(&id);
                return Err(error);
            }
            let read = self.keyring.get(&id);
            let cleanup = self.keyring.delete(&id);
            match (read, cleanup) {
                (Ok(found), Ok(())) if found == *value => Ok(()),
                (Err(e), _) | (_, Err(e)) => Err(e),
                _ => Err(keyring::Error::Invalid(
                    "diagnostic".into(),
                    "verification failed".into(),
                )),
            }
        })();
        match result {
            Ok(()) => {
                self.mark(&mut inner, "available", true, true);
                Ok(inner.status.clone())
            }
            Err(error) => {
                let state = keyring_error(error);
                self.mark(&mut inner, state, false, false);
                Err("OS keyring verification failed or could not clean up its diagnostic entry. Check your keyring and try again.".into())
            }
        }
    }
    pub fn create_vault(&self, password: String, reset: bool) -> Result<StorageStatus, String> {
        let password = Zeroizing::new(password);
        let mut inner = self.inner.lock().unwrap();
        let vault = Vault::create(&self.vault_path(), &self.profile, &password, reset)?;
        inner.status.vault_exists = true;
        *self.cached_status.lock().unwrap() = inner.status.clone();
        // If selection fails the prior backend remains active and the vault is not lost.
        if inner.backend != Backend::Vault {
            atomic_write(
                &self.directory.join("credential-backend"),
                b"localVault\n",
                false,
            )?;
        }
        inner.vault = Some(vault);
        inner.backend = Backend::Vault;
        inner.status.backend = "localVault";
        self.mark(&mut inner, "available", true, true);
        Ok(inner.status.clone())
    }
    pub fn unlock(&self, password: String) -> Result<StorageStatus, String> {
        let password = Zeroizing::new(password);
        let mut inner = self.inner.lock().unwrap();
        let vault = Vault::open(&self.vault_path(), &self.profile, &password)?;
        if inner.backend != Backend::Vault {
            atomic_write(
                &self.directory.join("credential-backend"),
                b"localVault\n",
                false,
            )?;
        }
        inner.backend = Backend::Vault;
        inner.vault = Some(vault);
        inner.status.backend = "localVault";
        self.mark(&mut inner, "available", true, true);
        Ok(inner.status.clone())
    }
    pub fn lock(&self) -> Result<StorageStatus, String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.backend != Backend::Vault {
            return Err("The local vault is not selected.".into());
        }
        inner.vault = None;
        self.mark(&mut inner, "locked", false, false);
        Ok(inner.status.clone())
    }
    pub fn select_keyring(&self) -> Result<StorageStatus, String> {
        let mut inner = self.inner.lock().unwrap();
        atomic_write(
            &self.directory.join("credential-backend"),
            b"osKeyring\n",
            false,
        )?;
        inner.vault = None;
        inner.backend = Backend::Keyring;
        inner.status.backend = "osKeyring";
        inner.status.state = "unknown";
        inner.status.checked_at = None;
        inner.status.detail = None;
        inner.status.read_verified = false;
        inner.status.write_verified = false;
        *self.cached_status.lock().unwrap() = inner.status.clone();
        Ok(inner.status.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeKeyring {
        entries: Mutex<HashMap<String, String>>,
        failure: Mutex<Option<&'static str>>,
    }
    impl FakeKeyring {
        fn fail(&self, operation: &str) -> keyring::Result<()> {
            if self.failure.lock().unwrap().as_deref() == Some(operation) {
                Err(keyring::Error::NoStorageAccess(Box::new(
                    std::io::Error::other("sensitive backend details"),
                )))
            } else {
                Ok(())
            }
        }
    }
    impl KeyringAccess for FakeKeyring {
        fn get(&self, id: &str) -> keyring::Result<String> {
            self.fail("get")?;
            if *self.failure.lock().unwrap() == Some("mismatch") {
                return Ok("unexpected".into());
            }
            self.entries
                .lock()
                .unwrap()
                .get(id)
                .cloned()
                .ok_or(keyring::Error::NoEntry)
        }
        fn set(&self, id: &str, value: &str) -> keyring::Result<()> {
            self.fail("set")?;
            self.entries.lock().unwrap().insert(id.into(), value.into());
            Ok(())
        }
        fn delete(&self, id: &str) -> keyring::Result<()> {
            self.fail("delete")?;
            self.entries
                .lock()
                .unwrap()
                .remove(id)
                .map(|_| ())
                .ok_or(keyring::Error::NoEntry)
        }
    }

    #[test]
    fn fake_keyring_distinguishes_missing_errors_and_verifies_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(FakeKeyring::default());
        let manager =
            CredentialManager::with_keyring(fake.clone(), "profile".into(), dir.path()).unwrap();
        assert!(manager.get("missing").unwrap().is_none());
        assert!(manager.status().read_verified);
        assert!(!manager.status().write_verified);
        manager.set("provider", "private token").unwrap();
        assert_eq!(
            manager.get("provider").unwrap().as_deref(),
            Some("private token")
        );
        let status = manager.verify().unwrap();
        assert!(status.read_verified && status.write_verified);
        assert_eq!(fake.entries.lock().unwrap().len(), 1);
        manager.delete("provider").unwrap();
        manager.delete("provider").unwrap();
        for operation in ["get", "set", "delete", "mismatch"] {
            *fake.failure.lock().unwrap() = Some(operation);
            let error = manager.verify().err().unwrap();
            assert!(!error.contains("sensitive"));
            assert!(!error.contains("private token"));
            assert!(!manager.status().write_verified);
            if operation == "set" {
                assert!(manager.set("provider", "secret").is_err());
            }
            if operation == "get" {
                assert!(manager.get("provider").is_err());
            }
            if operation == "delete" {
                assert!(manager.delete("provider").is_err());
            }
        }
        *fake.failure.lock().unwrap() = None;
        assert!(manager.verify().is_ok());
    }

    #[test]
    fn vault_selection_lock_reset_and_restart_are_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let manager = CredentialManager::new("test".into(), "profile".into(), dir.path()).unwrap();
        assert_eq!(manager.status().backend, "osKeyring");
        assert_eq!(manager.status().state, "unknown");
        manager.create_vault("correct".into(), false).unwrap();
        manager.set("provider", "token").unwrap();
        assert_eq!(manager.get("provider").unwrap().as_deref(), Some("token"));
        assert!(manager.get("missing").unwrap().is_none());
        manager.lock().unwrap();
        assert!(manager.get("provider").unwrap_err().contains("locked"));
        assert!(manager.set("provider", "token").is_err());
        assert!(manager.delete("provider").is_err());
        assert!(manager.unlock("wrong".into()).is_err());
        let reopened = CredentialManager::new("test".into(), "profile".into(), dir.path()).unwrap();
        assert_eq!(reopened.status().state, "locked");
        reopened.unlock("correct".into()).unwrap();
        assert_eq!(reopened.get("provider").unwrap().as_deref(), Some("token"));
        reopened.delete("provider").unwrap();
        assert!(reopened.get("provider").unwrap().is_none());
        reopened.select_keyring().unwrap();
        assert_eq!(reopened.status().backend, "osKeyring");
        assert!(reopened.create_vault("new".into(), false).is_err());
        reopened.unlock("correct".into()).unwrap();
        reopened.set("provider", "old-token").unwrap();
        reopened.create_vault("new".into(), true).unwrap();
        assert!(reopened.get("provider").unwrap().is_none());
        reopened.lock().unwrap();
        assert!(reopened.unlock("correct".into()).is_err());
        reopened.unlock("new".into()).unwrap();
    }

    #[test]
    fn invalid_selection_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("credential-backend"), "unknown").unwrap();
        assert!(CredentialManager::new("test".into(), "profile".into(), dir.path()).is_err());
    }
}
