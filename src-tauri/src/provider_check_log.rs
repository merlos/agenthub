use crate::model::Provider;
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_ROTATED_FILES: usize = 100;
const RETENTION_DAYS: i64 = 30;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckFailure<'a> {
    timestamp: DateTime<Utc>,
    provider_id: &'a str,
    provider_name: &'a str,
    provider_kind: &'a str,
    model: &'a str,
    endpoint_origin: Option<String>,
    method: &'static str,
    endpoint: &'static str,
    http_status: Option<u16>,
    duration_ms: u128,
    detail: &'static str,
}

/// Append safe metadata for a failed check. Request/response bodies and credentials
/// are deliberately never accepted by this logger.
pub fn log_failure(
    data_directory: &Path,
    provider: &Provider,
    http_status: Option<u16>,
    detail: &'static str,
    started: Instant,
) -> anyhow::Result<()> {
    let directory = data_directory.join("provider-checks");
    create_private_directory(&directory)?;
    prune(&directory)?;
    let now = Utc::now();
    let entry = CheckFailure {
        timestamp: now,
        provider_id: &provider.id,
        provider_name: &provider.name,
        provider_kind: &provider.kind,
        model: &provider.default_model,
        endpoint_origin: endpoint_origin(&provider.base_url),
        method: "POST",
        endpoint: "/chat/completions",
        http_status,
        duration_ms: started.elapsed().as_millis(),
        detail,
    };
    let mut encoded = serde_json::to_vec(&entry)?;
    encoded.push(b'\n');
    let path = output_path(&directory, now, encoded.len() as u64)?;
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(&encoded)?;
    Ok(())
}

fn create_private_directory(directory: &Path) -> anyhow::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(directory)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        anyhow::bail!("provider check log directory is not a private directory");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn endpoint_origin(base_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(base_url).ok()?;
    let host = url.host_str()?;
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Some(format!("{}://{host}{port}", url.scheme()))
}

fn output_path(
    directory: &Path,
    now: DateTime<Utc>,
    additional_bytes: u64,
) -> anyhow::Result<PathBuf> {
    let base = now.format("provider-checks-%Y-%m-%d").to_string();
    for index in 0..MAX_ROTATED_FILES {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let path = directory.join(format!("{base}{suffix}.jsonl"));
        let size = fs::metadata(&path)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if size.saturating_add(additional_bytes) <= MAX_FILE_BYTES {
            return Ok(path);
        }
    }
    anyhow::bail!("provider check log rotation limit reached")
}

fn prune(directory: &Path) -> anyhow::Result<()> {
    let cutoff = std::time::SystemTime::now()
        - std::time::Duration::from_secs(Duration::days(RETENTION_DAYS).num_seconds() as u64);
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("provider-checks-")
            && path.extension().and_then(|value| value.to_str()) == Some("jsonl")
            && entry.metadata()?.modified()? < cutoff
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;

    fn provider() -> Provider {
        Provider {
            id: "provider-id".into(),
            name: "Test provider".into(),
            kind: "azure".into(),
            base_url: "https://user:secret@example.test/proxy?api-key=secret".into(),
            default_model: "my-deployment".into(),
            prefix: "az".into(),
            is_default: true,
            has_secret: true,
        }
    }

    #[test]
    fn failure_log_contains_safe_metadata_without_credentials_or_bodies() {
        let directory = tempfile::tempdir().unwrap();
        log_failure(
            directory.path(),
            &provider(),
            Some(400),
            "The provider rejected the test request.",
            Instant::now(),
        )
        .unwrap();
        let entry = fs::read_to_string(
            directory.path().join("provider-checks").join(
                Utc::now()
                    .format("provider-checks-%Y-%m-%d.jsonl")
                    .to_string(),
            ),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(entry.trim()).unwrap();
        assert_eq!(value["providerId"], "provider-id");
        assert_eq!(value["model"], "my-deployment");
        assert_eq!(value["endpointOrigin"], "https://example.test");
        assert_eq!(value["method"], "POST");
        assert_eq!(value["endpoint"], "/chat/completions");
        assert_eq!(value["httpStatus"], 400);
        assert!(value["durationMs"].is_number());
        assert!(!entry.contains("secret"));
        assert!(!entry.contains("api-key"));
        assert!(!entry.contains("messages"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(directory.path().join("provider-checks"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(
                    directory.path().join("provider-checks").join(
                        Utc::now()
                            .format("provider-checks-%Y-%m-%d.jsonl")
                            .to_string()
                    )
                )
                .unwrap()
                .permissions()
                .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn endpoint_origin_omits_paths_queries_and_userinfo() {
        assert_eq!(
            endpoint_origin("http://user:secret@localhost:11434/v1?token=secret").as_deref(),
            Some("http://localhost:11434")
        );
        assert_eq!(endpoint_origin("not a url"), None);
    }

    #[test]
    fn rotates_at_limit_and_prunes_expired_provider_logs() {
        let directory = tempfile::tempdir().unwrap();
        let log_directory = directory.path().join("provider-checks");
        fs::create_dir_all(&log_directory).unwrap();
        let today = Utc::now().format("provider-checks-%Y-%m-%d").to_string();
        fs::write(
            log_directory.join(format!("{today}.jsonl")),
            vec![b'x'; MAX_FILE_BYTES as usize],
        )
        .unwrap();
        let old_path = log_directory.join("provider-checks-2000-01-01.jsonl");
        fs::write(&old_path, "old").unwrap();
        let old_time =
            std::time::SystemTime::now() - std::time::Duration::from_secs(31 * 24 * 60 * 60);
        OpenOptions::new()
            .write(true)
            .open(&old_path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old_time))
            .unwrap();
        log_failure(
            directory.path(),
            &provider(),
            None,
            "Could not connect.",
            Instant::now(),
        )
        .unwrap();
        assert!(log_directory.join(format!("{today}-1.jsonl")).exists());
        assert!(
            fs::metadata(log_directory.join(format!("{today}-1.jsonl")))
                .unwrap()
                .len()
                <= MAX_FILE_BYTES
        );
        assert!(!old_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlink_as_the_provider_check_log_directory() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        symlink(target.path(), directory.path().join("provider-checks")).unwrap();
        let error = log_failure(
            directory.path(),
            &provider(),
            None,
            "Could not connect.",
            Instant::now(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("not a private directory"));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn refuses_to_exceed_daily_rotation_limit() {
        let directory = tempfile::tempdir().unwrap();
        let log_directory = directory.path().join("provider-checks");
        fs::create_dir_all(&log_directory).unwrap();
        let today = Utc::now().format("provider-checks-%Y-%m-%d").to_string();
        for index in 0..MAX_ROTATED_FILES {
            let suffix = if index == 0 {
                String::new()
            } else {
                format!("-{index}")
            };
            fs::File::create(log_directory.join(format!("{today}{suffix}.jsonl")))
                .unwrap()
                .set_len(MAX_FILE_BYTES)
                .unwrap();
        }
        let error = log_failure(
            directory.path(),
            &provider(),
            None,
            "Could not connect.",
            Instant::now(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("rotation limit"));
    }
}
