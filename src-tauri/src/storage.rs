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
