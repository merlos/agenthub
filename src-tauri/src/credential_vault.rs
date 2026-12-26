//! Password-protected, profile-bound credential vault. The on-disk format has fixed,
//! bounded Argon2id parameters and authenticated version, salt and profile identity.
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"AHVAULT1";
const MAX_FILE: u64 = 4 * 1024 * 1024;
const HEADER: usize = 8 + 16 + 24;

pub struct Vault {
    key: Zeroizing<[u8; 32]>,
    salt: [u8; 16],
    entries: HashMap<String, Zeroizing<String>>,
}

fn derive(password: &str, salt: &[u8; 16]) -> Result<Zeroizing<[u8; 32]>, String> {
    if password.is_empty() {
        return Err("A vault password is required.".into());
    }
    let params =
        Params::new(65536, 3, 1, Some(32)).map_err(|_| "Could not initialize vault encryption.")?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| "Could not derive the vault key.")?;
    Ok(key)
}

fn regular_file(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => Ok(true),
        Ok(_) => Err("Vault path is not a regular file.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Could not inspect the vault file.".into()),
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8], create_only: bool) -> Result<(), String> {
    if regular_file(path)? && create_only {
        return Err("A vault already exists. Unlock or reset it instead.".into());
    }
    let directory = path.parent().ok_or("Invalid credential storage path.")?;
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "Could not create credential storage file.")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "Could not protect credential storage file.")?;
    }
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Could not write credential storage file.")?;
    // Refuse to replace a symlink or special file, including one created since the first check.
    regular_file(path)?;
    if create_only {
        file.persist_noclobber(path)
            .map_err(|_| "Could not create credential storage file.")?;
    } else {
        file.persist(path)
            .map_err(|_| "Could not replace credential storage file.")?;
    }
    #[cfg(unix)]
    {
        let _ = fs::File::open(directory).and_then(|dir| dir.sync_all());
    }
    Ok(())
}

impl Vault {
    pub fn create(path: &Path, profile: &str, password: &str, reset: bool) -> Result<Self, String> {
        let mut salt = [0; 16];
        OsRng.fill_bytes(&mut salt);
        let vault = Self {
            key: derive(password, &salt)?,
            salt,
            entries: HashMap::new(),
        };
        vault.save(path, profile, !reset)?;
        Ok(vault)
    }
    pub fn open(path: &Path, profile: &str, password: &str) -> Result<Self, String> {
        if !regular_file(path)? {
            return Err("The local vault file is missing.".into());
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = options
            .open(path)
            .map_err(|_| "Could not open the vault.")?;
        if !file
            .metadata()
            .map_err(|_| "Could not inspect the vault.")?
            .file_type()
            .is_file()
        {
            return Err("Vault path is not a regular file.".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read the vault.")?;
        if bytes.len() as u64 > MAX_FILE || bytes.len() < HEADER + 16 || &bytes[..8] != MAGIC {
            return Err("The vault is damaged or has an unsupported format.".into());
        }
        let mut salt = [0; 16];
        salt.copy_from_slice(&bytes[8..24]);
        let key = derive(password, &salt)?;
        let mut aad = bytes[..24].to_vec();
        aad.extend_from_slice(profile.as_bytes());
        let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref())
            .map_err(|_| "Could not initialize vault encryption.")?;
        let plaintext = Zeroizing::new(cipher.decrypt(XNonce::from_slice(&bytes[24..HEADER]), Payload { msg: &bytes[HEADER..], aad: &aad }).map_err(|_| "Could not unlock the vault. The password may be incorrect, or the vault may be damaged.")?);
        let entries: HashMap<String, Zeroizing<String>> =
            serde_json::from_slice::<HashMap<String, String>>(&plaintext)
                .map_err(|_| "The vault contents are damaged.")?
                .into_iter()
                .map(|(id, value)| (id, Zeroizing::new(value)))
                .collect();
        Ok(Self { key, salt, entries })
    }
    fn save(&self, path: &Path, profile: &str, create_only: bool) -> Result<(), String> {
        let mut nonce = [0; 24];
        OsRng.fill_bytes(&mut nonce);
        let mut bytes = Vec::from(MAGIC.as_slice());
        bytes.extend_from_slice(&self.salt);
        let mut aad = bytes.clone();
        aad.extend_from_slice(profile.as_bytes());
        bytes.extend_from_slice(&nonce);
        let plaintext = Zeroizing::new(
            serde_json::to_vec(
                &self
                    .entries
                    .iter()
                    .map(|(id, secret)| (id, secret.as_str()))
                    .collect::<HashMap<_, _>>(),
            )
            .map_err(|_| "Could not encode the vault.")?,
        );
        let cipher = XChaCha20Poly1305::new_from_slice(self.key.as_ref())
            .map_err(|_| "Could not initialize vault encryption.")?;
        bytes.extend(
            cipher
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        msg: &plaintext,
                        aad: &aad,
                    },
                )
                .map_err(|_| "Could not encrypt the vault.")?,
        );
        if bytes.len() as u64 > MAX_FILE {
            return Err("The vault is too large.".into());
        }
        atomic_write(path, &bytes, create_only)
    }
    pub fn get(&self, id: &str) -> Option<String> {
        self.entries.get(id).map(|s| s.to_string())
    }
    pub fn set(
        &mut self,
        path: &Path,
        profile: &str,
        id: &str,
        value: Option<&str>,
    ) -> Result<(), String> {
        let previous = match value {
            Some(value) => self
                .entries
                .insert(id.to_owned(), Zeroizing::new(value.to_owned())),
            None => self.entries.remove(id),
        };
        if let Err(error) = self.save(path, profile, false) {
            match previous {
                Some(value) => {
                    self.entries.insert(id.to_owned(), value);
                }
                None => {
                    self.entries.remove(id);
                }
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_empty_password_missing_and_malformed_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        assert!(Vault::create(&path, "profile", "", false).is_err());
        assert!(Vault::open(&path, "profile", "password").is_err());
        fs::write(&path, b"short").unwrap();
        assert!(Vault::open(&path, "profile", "password").is_err());
        fs::write(&path, vec![0; MAX_FILE as usize + 1]).unwrap();
        assert!(Vault::open(&path, "profile", "password").is_err());
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(Vault::open(&path, "profile", "password").is_err());
        assert!(atomic_write(&path, b"value", false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_and_uses_private_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let target = dir.path().join("target");
        fs::write(&target, b"untouched").unwrap();
        symlink(&target, &path).unwrap();
        assert!(Vault::open(&path, "profile", "password").is_err());
        assert!(atomic_write(&path, b"replacement", false).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
        fs::remove_file(&path).unwrap();
        let mut vault = Vault::create(&path, "profile", "password", false).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let before = fs::read(&path).unwrap();
        vault.set(&path, "profile", "id", Some("key")).unwrap();
        let after = fs::read(&path).unwrap();
        assert_ne!(&before[24..HEADER], &after[24..HEADER]);
        let impossible = dir.path().join("missing").join("vault");
        assert!(vault
            .set(&impossible, "profile", "id", Some("other"))
            .is_err());
        assert_eq!(vault.get("id").as_deref(), Some("key"));
        assert_eq!(fs::read(&path).unwrap(), after);
    }

    #[test]
    fn vault_roundtrip_and_profile_binding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut vault = Vault::create(&path, "profile", "correct horse", false).unwrap();
        assert!(Vault::create(&path, "profile", "password", false).is_err());
        vault
            .set(&path, "profile", "provider", Some("secret-token"))
            .unwrap();
        let contents = fs::read(&path).unwrap();
        assert!(!contents.windows(12).any(|w| w == b"secret-token"));
        assert!(Vault::open(&path, "profile", "wrong").is_err());
        assert!(Vault::open(&path, "other", "correct horse").is_err());
        let mut reopened = Vault::open(&path, "profile", "correct horse").unwrap();
        assert_eq!(reopened.get("provider").as_deref(), Some("secret-token"));
        reopened.set(&path, "profile", "provider", None).unwrap();
        assert!(Vault::open(&path, "profile", "correct horse")
            .unwrap()
            .get("provider")
            .is_none());
        let mut corrupted = fs::read(&path).unwrap();
        *corrupted.last_mut().unwrap() ^= 1;
        fs::write(&path, corrupted).unwrap();
        assert!(Vault::open(&path, "profile", "correct horse").is_err());
    }
}
