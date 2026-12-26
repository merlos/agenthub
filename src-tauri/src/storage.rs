use crate::config::Config;
use anyhow::Context;
use rusqlite::{params, Connection, OpenFlags};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

pub fn data_dir() -> anyhow::Result<PathBuf> {
    Ok(dirs::home_dir()
        .context("Could not determine the home directory for Agenthub data")?
        .join(".agenthub"))
}

pub fn create_data_dir(data_dir: &Path) -> anyhow::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(data_dir)?;
    Ok(())
}

pub fn resolve_data_directory(config: &Config, config_path: &Path, default: &Path) -> PathBuf {
    match config.storage.data_directory.as_deref() {
        None => default.to_path_buf(),
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => config_path.parent().unwrap_or(Path::new(".")).join(path),
    }
}

#[derive(Debug)]
pub struct Profile {
    pub directory: PathBuf,
    pub id: String,
    pub credential_service: String,
    pub lock: File,
    pub is_default_location: bool,
}

/// Identity travels with the folder, rather than depending on its name or path.
/// Callers keep the returned lock alive for the entire process.
pub fn open_profile(directory: &Path, default_directory: &Path) -> anyhow::Result<Profile> {
    create_data_dir(directory).context("Could not create the Agenthub data directory")?;
    let directory =
        fs::canonicalize(directory).context("Could not resolve the Agenthub data directory")?;
    let is_default_location =
        fs::canonicalize(default_directory).is_ok_and(|default| default == directory);
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("agenthub.lock"))
        .context("Could not open the Agenthub instance lock")?;
    lock.try_lock().context("Could not acquire the Agenthub instance lock (another instance may be running in this data folder)")?;
    let id = profile_identity(&directory, is_default_location)?;
    let credential_service = credential_service(&id);
    Ok(Profile {
        directory,
        id,
        credential_service,
        lock,
        is_default_location,
    })
}

pub fn credential_service(id: &str) -> String {
    if id == "default" {
        "agenthub".into()
    } else {
        format!("agenthub.profile.{id}")
    }
}

fn profile_identity(directory: &Path, default_location: bool) -> anyhow::Result<String> {
    let path = directory.join(".profile-id");
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            anyhow::ensure!(
                metadata.file_type().is_file(),
                "Agenthub profile identity must be a regular file"
            );
            let text =
                fs::read_to_string(&path).context("Could not read Agenthub profile identity")?;
            let id = text.trim();
            anyhow::ensure!(id == "default" || uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id), "Invalid Agenthub profile identity; restore the original .profile-id file rather than regenerating it");
            Ok(id.into())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            anyhow::ensure!(default_location || !directory.join("agenthub.db").exists(), "Data folder contains a database but no .profile-id; restore its original identity or select a new empty folder");
            let id = if default_location {
                "default".into()
            } else {
                uuid::Uuid::new_v4().to_string()
            };
            let mut temp = tempfile::NamedTempFile::new_in(directory)?;
            use std::io::Write;
            writeln!(temp, "{id}")?;
            temp.as_file().sync_all()?;
            temp.persist_noclobber(path)
                .context("Could not save Agenthub profile identity")?;
            Ok(id)
        }
        Err(error) => Err(error).context("Could not inspect Agenthub profile identity"),
    }
}

/// Copies legacy data without deleting or overwriting anything. The database is
/// snapshotted through SQLite so committed WAL transactions are included.
pub fn prepare(config_dir: &Path, data_dir: &Path, use_default_logs: bool) -> anyhow::Result<()> {
    create_data_dir(data_dir)?;
    let legacy_database = config_dir.join("agenthub.db");
    let database = data_dir.join("agenthub.db");
    if legacy_database.exists() && !database.exists() {
        migrate_database(&legacy_database, &database)?;
    }
    if use_default_logs {
        migrate_logs(&config_dir.join("conversations"), data_dir)?;
    }
    Ok(())
}

fn migrate_database(source: &Path, destination: &Path) -> anyhow::Result<()> {
    let temp =
        tempfile::NamedTempFile::new_in(destination.parent().context("Invalid data directory")?)?;
    let path = temp
        .path()
        .to_str()
        .context("Data directory path is not valid Unicode")?;
    let connection = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("Could not open the existing Agenthub database for migration")?;
    connection
        .execute("VACUUM INTO ?1", params![path])
        .context("Could not copy the existing Agenthub database")?;
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(destination) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error.into()),
    }
}

fn migrate_logs(source: &Path, data_dir: &Path) -> anyhow::Result<()> {
    let marker = data_dir.join(".legacy-conversations-imported");
    if marker.exists() || !source.exists() {
        return Ok(());
    }
    let destination = data_dir.join("conversations");
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if !entry.file_type()?.is_file()
            || entry.path().extension().and_then(|v| v.to_str()) != Some("jsonl")
        {
            continue;
        }
        let target = destination.join(entry.file_name());
        if target.exists() {
            continue;
        }
        let mut input = File::open(entry.path())?;
        let metadata = input.metadata()?;
        let mut temp = tempfile::NamedTempFile::new_in(&destination)?;
        io::copy(&mut input, &mut temp)?;
        temp.as_file()
            .set_times(fs::FileTimes::new().set_modified(metadata.modified()?))?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(target) {
            Ok(_) => (),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.error.into()),
        }
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_storage_relative_to_configuration_not_working_directory() {
        let mut config = Config::default();
        let path = Path::new("/configs/work.toml");
        let default = Path::new("/data/default");
        assert_eq!(resolve_data_directory(&config, path, default), default);
        config.storage.data_directory = Some(PathBuf::from("work"));
        assert_eq!(
            resolve_data_directory(&config, path, default),
            Path::new("/configs/work")
        );
        config.storage.data_directory = Some(PathBuf::from("/custom/work"));
        assert_eq!(
            resolve_data_directory(&config, path, default),
            Path::new("/custom/work")
        );
    }

    #[test]
    fn separates_profiles_and_locks_and_preserves_identity_when_moved() {
        let d = tempfile::tempdir().unwrap();
        let default = d.path().join("default");
        let work = d.path().join("work");
        let first = open_profile(&work, &default).unwrap();
        assert!(!first.is_default_location);
        assert_eq!(
            first.credential_service,
            format!("agenthub.profile.{}", first.id)
        );
        assert!(open_profile(&work, &default).is_err());
        let second = open_profile(&d.path().join("personal"), &default).unwrap();
        assert_ne!(first.id, second.id);
        let original_id = first.id.clone();
        drop(first);
        let moved = d.path().join("moved");
        fs::rename(work, &moved).unwrap();
        assert_eq!(open_profile(&moved, &default).unwrap().id, original_id);
    }

    #[test]
    fn default_identity_keeps_legacy_credentials_even_after_move() {
        let d = tempfile::tempdir().unwrap();
        let default = d.path().join("default");
        let profile = open_profile(&default, &default).unwrap();
        assert!(profile.is_default_location);
        assert_eq!(profile.id, "default");
        assert_eq!(profile.credential_service, "agenthub");
        drop(profile);
        let moved = d.path().join("moved");
        fs::rename(&default, &moved).unwrap();
        let profile = open_profile(&moved, &default).unwrap();
        assert_eq!(profile.credential_service, "agenthub");
        assert!(!profile.is_default_location);
    }

    #[test]
    fn rejects_invalid_identity_and_inaccessible_data_folder() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join(".profile-id");
        for text in ["", "invalid", "../other", "DEFAULT"] {
            fs::write(&path, text).unwrap();
            assert!(open_profile(d.path(), &d.path().join("default")).is_err());
        }
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(open_profile(d.path(), d.path()).is_err());
        let file = d.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(open_profile(&file, d.path()).is_err());
    }

    #[test]
    fn does_not_regenerate_a_missing_custom_identity_for_an_existing_database() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("agenthub.db"), "").unwrap();
        assert!(open_profile(d.path(), &d.path().join("default"))
            .unwrap_err()
            .to_string()
            .contains("no .profile-id"));
    }

    #[cfg(unix)]
    #[test]
    fn aliases_share_lock_and_identity_symlinks_are_rejected() {
        let d = tempfile::tempdir().unwrap();
        let default = d.path().join("default");
        let profile = open_profile(&default, &default).unwrap();
        let alias = d.path().join("alias");
        std::os::unix::fs::symlink(&default, &alias).unwrap();
        assert!(open_profile(&alias, &default).is_err());
        drop(profile);
        let aliased = open_profile(&alias, &default).unwrap();
        assert!(aliased.is_default_location);
        assert_eq!(aliased.id, "default");
        drop(aliased);
        fs::remove_file(default.join(".profile-id")).unwrap();
        let target = d.path().join("identity");
        fs::write(&target, "default").unwrap();
        std::os::unix::fs::symlink(target, default.join(".profile-id")).unwrap();
        assert!(open_profile(&default, &default).is_err());
    }

    #[test]
    fn copies_sqlite_snapshot_including_wal_and_keeps_original() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let new = d.path().join("data");
        fs::create_dir(&old).unwrap();
        let conn = Connection::open(old.join("agenthub.db")).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE items (id INTEGER); INSERT INTO items VALUES (42);").unwrap();
        prepare(&old, &new, false).unwrap();
        let copied = Connection::open(new.join("agenthub.db")).unwrap();
        assert_eq!(
            copied
                .query_row("SELECT id FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            42
        );
        assert!(old.join("agenthub.db").exists());
        conn.execute("INSERT INTO items VALUES (43)", []).unwrap();
        prepare(&old, &new, false).unwrap();
        assert_eq!(
            copied
                .query_row("SELECT count(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn rejects_invalid_legacy_database_without_creating_a_destination() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let new = d.path().join("data");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("agenthub.db"), "not a sqlite database").unwrap();
        assert!(prepare(&old, &new, false).is_err());
        assert!(!new.join("agenthub.db").exists());
        assert_eq!(
            fs::read_to_string(old.join("agenthub.db")).unwrap(),
            "not a sqlite database"
        );
    }

    #[cfg(unix)]
    #[test]
    fn creates_private_data_and_log_files() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let new = d.path().join("data");
        fs::create_dir_all(old.join("conversations")).unwrap();
        fs::write(old.join("conversations/one.jsonl"), "log").unwrap();
        prepare(&old, &new, true).unwrap();
        assert_eq!(fs::metadata(&new).unwrap().permissions().mode() & 0o077, 0);
        assert_eq!(
            fs::metadata(new.join("conversations/one.jsonl"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn does_not_copy_log_symlinks() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let new = d.path().join("data");
        fs::create_dir_all(old.join("conversations")).unwrap();
        fs::write(d.path().join("private"), "not a log").unwrap();
        std::os::unix::fs::symlink(
            d.path().join("private"),
            old.join("conversations/link.jsonl"),
        )
        .unwrap();
        prepare(&old, &new, true).unwrap();
        assert!(!new.join("conversations/link.jsonl").exists());
    }

    #[test]
    fn copies_logs_once_preserving_dates_without_overwriting() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let logs = old.join("conversations");
        let new = d.path().join("data");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("one.jsonl"), "old log").unwrap();
        fs::write(logs.join("other.txt"), "ignore").unwrap();
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        OpenOptions::new()
            .write(true)
            .open(logs.join("one.jsonl"))
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(time))
            .unwrap();
        fs::create_dir_all(new.join("conversations")).unwrap();
        fs::write(new.join("conversations/existing.jsonl"), "new log").unwrap();
        fs::write(logs.join("existing.jsonl"), "legacy log").unwrap();
        prepare(&old, &new, true).unwrap();
        assert_eq!(
            fs::read_to_string(new.join("conversations/one.jsonl")).unwrap(),
            "old log"
        );
        assert_eq!(
            fs::metadata(new.join("conversations/one.jsonl"))
                .unwrap()
                .modified()
                .unwrap(),
            time
        );
        assert_eq!(
            fs::read_to_string(new.join("conversations/existing.jsonl")).unwrap(),
            "new log"
        );
        assert!(!new.join("conversations/other.txt").exists());
        assert!(logs.join("one.jsonl").exists());
        fs::write(logs.join("later.jsonl"), "later").unwrap();
        prepare(&old, &new, true).unwrap();
        assert!(!new.join("conversations/later.jsonl").exists());
    }

    #[test]
    fn leaves_custom_and_missing_log_directories_alone() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("config");
        let new = d.path().join("data");
        fs::create_dir_all(old.join("conversations")).unwrap();
        fs::write(old.join("conversations/old.jsonl"), "old").unwrap();
        prepare(&old, &new, false).unwrap();
        assert!(!new.join("conversations").exists());
        prepare(&d.path().join("missing"), &new, true).unwrap();
        assert!(!new.join("conversations").exists());
    }
}
