use anyhow::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use toml_edit::{value, DocumentMut, Item};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub storage: Storage,
    pub server: Server,
    pub privacy: Privacy,
    pub retention: Retention,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Storage {
    /// Relative paths are resolved against the selected configuration's directory.
    pub data_directory: Option<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub bind: String,
    pub port_start: u16,
    pub port_end: u16,
    pub request_timeout_seconds: u64,
    pub auto_check_availability: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    pub log_conversations: bool,
    #[serde(deserialize_with = "deserialize_log_directory")]
    pub conversation_log_directory: Option<PathBuf>,
    pub conversation_retention_days: u64,
    pub conversation_max_file_mb: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    /// Zero retains request metadata indefinitely.
    pub request_metadata_days: u64,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port_start: 43100,
            port_end: 43999,
            request_timeout_seconds: 1800,
            auto_check_availability: true,
        }
    }
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            log_conversations: false,
            conversation_log_directory: None,
            conversation_retention_days: 30,
            conversation_max_file_mb: 500,
        }
    }
}

fn deserialize_log_directory<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PathBuf>, D::Error> {
    Ok(Option::<PathBuf>::deserialize(deserializer)?.filter(|path| !path.as_os_str().is_empty()))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsValues {
    pub port_start: u16,
    pub port_end: u16,
    pub request_timeout_seconds: u64,
    pub log_conversations: bool,
    pub auto_check_availability: bool,
    pub conversation_log_directory: Option<PathBuf>,
    pub conversation_retention_days: u64,
    pub conversation_max_file_mb: u64,
    pub request_metadata_days: u64,
}

impl From<&Config> for SettingsValues {
    fn from(config: &Config) -> Self {
        Self {
            port_start: config.server.port_start,
            port_end: config.server.port_end,
            request_timeout_seconds: config.server.request_timeout_seconds,
            log_conversations: config.privacy.log_conversations,
            auto_check_availability: config.server.auto_check_availability,
            conversation_log_directory: config.privacy.conversation_log_directory.clone(),
            conversation_retention_days: config.privacy.conversation_retention_days,
            conversation_max_file_mb: config.privacy.conversation_max_file_mb,
            request_metadata_days: config.retention.request_metadata_days,
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("agenthub")
}
pub fn load(path: &Path) -> anyhow::Result<Config> {
    match fs::read_to_string(path) {
        Ok(text) => parse_config(&text, path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
            fs::write(path, toml::to_string_pretty(&config)?)?;
            Ok(config)
        }
        Err(error) => {
            Err(error).with_context(|| format!("Could not read configuration {}", path.display()))
        }
    }
}

pub fn load_existing(path: &Path) -> anyhow::Result<Config> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("Could not read configuration {}", path.display()))?;
    parse_config(&text, path)
}

fn parse_config(text: &str, path: &Path) -> anyhow::Result<Config> {
    // Do not include TOML excerpts, which could contain sensitive user content.
    let config: Config = toml::from_str(text).map_err(|_| {
        anyhow::anyhow!(
            "Configuration {} is invalid TOML or has invalid values",
            path.display()
        )
    })?;
    validate(&config).with_context(|| format!("Invalid configuration {}", path.display()))?;
    Ok(config)
}

fn validate(config: &Config) -> anyhow::Result<()> {
    if config
        .storage
        .data_directory
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        anyhow::bail!("storage.data_directory must not be empty; omit it to use the default");
    }
    if config.server.bind != "127.0.0.1" && config.server.bind != "::1" {
        anyhow::bail!("server.bind must be a loopback address (127.0.0.1 or ::1)");
    }
    if config.server.port_start == 0 {
        anyhow::bail!("server.port_start must be greater than zero");
    }
    if config.server.port_start > config.server.port_end {
        anyhow::bail!("server.port_start must not exceed server.port_end");
    }
    if config.server.request_timeout_seconds == 0 {
        anyhow::bail!("server.request_timeout_seconds must be greater than zero");
    }
    if config.privacy.conversation_max_file_mb == 0
        || config.privacy.conversation_max_file_mb > 1_000_000
    {
        anyhow::bail!("privacy.conversation_max_file_mb must be between 1 and 1000000");
    }
    if config.privacy.conversation_retention_days > 1_000_000
        || config.retention.request_metadata_days > 1_000_000
    {
        anyhow::bail!("retention days must not exceed 1000000");
    }
    if config.server.request_timeout_seconds > 31_536_000 {
        anyhow::bail!("server.request_timeout_seconds must not exceed 31536000");
    }
    Ok(())
}

fn revision(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[cfg(test)]
pub fn read_settings(path: &Path) -> anyhow::Result<(SettingsValues, String)> {
    let (config, revision) = read_snapshot(path)?;
    Ok((SettingsValues::from(&config), revision))
}

pub fn read_snapshot(path: &Path) -> anyhow::Result<(Config, String)> {
    let text = fs::read_to_string(path)?;
    let config: Config = toml::from_str(&text).map_err(|_| {
        anyhow::anyhow!(
            "Configuration is invalid TOML or has invalid values; fix it in the file before saving"
        )
    })?;
    validate(&config)?;
    Ok((config, revision(&text)))
}

fn update_item(
    doc: &mut DocumentMut,
    section: &str,
    key: &str,
    mut new: Item,
) -> anyhow::Result<()> {
    let table = doc
        .as_table_mut()
        .entry(section)
        .or_insert(Item::Table(toml_edit::Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| anyhow::anyhow!("Cannot safely edit configuration section {section}"))?;
    if let Some(old) = table.get_mut(key) {
        let old_value = old.as_value().ok_or_else(|| {
            anyhow::anyhow!("Cannot safely edit configuration field {section}.{key}")
        })?;
        *new.as_value_mut().unwrap().decor_mut() = old_value.decor().clone();
        *old = new;
    } else {
        table.insert(key, new);
    }
    Ok(())
}

pub fn save_settings(
    path: &Path,
    expected_revision: &str,
    settings: &SettingsValues,
) -> anyhow::Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        anyhow::bail!("Cannot safely replace a symlinked configuration file; edit it manually");
    }
    let text = fs::read_to_string(path)?;
    if revision(&text) != expected_revision {
        anyhow::bail!("Configuration changed outside Settings. Reload before saving.");
    }
    let mut config: Config = toml::from_str(&text)
        .map_err(|_| anyhow::anyhow!("Configuration is invalid; fix the file before saving"))?;
    validate(&config)?;
    let previous = SettingsValues::from(&config);
    config.server.port_start = settings.port_start;
    config.server.port_end = settings.port_end;
    config.server.request_timeout_seconds = settings.request_timeout_seconds;
    config.privacy.log_conversations = settings.log_conversations;
    config.server.auto_check_availability = settings.auto_check_availability;
    config.privacy.conversation_log_directory = settings
        .conversation_log_directory
        .clone()
        .filter(|p| !p.as_os_str().is_empty());
    config.privacy.conversation_retention_days = settings.conversation_retention_days;
    config.privacy.conversation_max_file_mb = settings.conversation_max_file_mb;
    config.retention.request_metadata_days = settings.request_metadata_days;
    validate(&config)?;
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!("Cannot safely edit the configuration file"))?;
    macro_rules! update {
        ($field:ident, $section:literal, $key:literal) => {
            if previous.$field != settings.$field {
                update_item(&mut doc, $section, $key, value(settings.$field as i64))?;
            }
        };
    }
    update!(port_start, "server", "port_start");
    update!(port_end, "server", "port_end");
    update!(request_timeout_seconds, "server", "request_timeout_seconds");
    update!(
        conversation_retention_days,
        "privacy",
        "conversation_retention_days"
    );
    update!(
        conversation_max_file_mb,
        "privacy",
        "conversation_max_file_mb"
    );
    update!(request_metadata_days, "retention", "request_metadata_days");
    if previous.log_conversations != settings.log_conversations {
        update_item(
            &mut doc,
            "privacy",
            "log_conversations",
            value(settings.log_conversations),
        )?;
    }
    if previous.auto_check_availability != settings.auto_check_availability {
        update_item(
            &mut doc,
            "server",
            "auto_check_availability",
            value(settings.auto_check_availability),
        )?;
    }
    if previous.conversation_log_directory != config.privacy.conversation_log_directory {
        // An empty string represents the default directory without removing comments attached to the key.
        let directory = config
            .privacy
            .conversation_log_directory
            .as_deref()
            .unwrap_or(Path::new(""));
        let directory = directory
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Log directory must be valid Unicode"))?;
        update_item(
            &mut doc,
            "privacy",
            "conversation_log_directory",
            value(directory),
        )?;
    }
    let mut output = doc.to_string();
    if text.contains("\r\n") {
        if text.replace("\r\n", "").contains('\n') {
            anyhow::bail!("Cannot safely edit a configuration file with mixed line endings; normalize them first");
        }
        output = output.replace('\n', "\r\n");
    }
    let check: Config = toml::from_str(&output)
        .map_err(|_| anyhow::anyhow!("Cannot safely update the configuration file"))?;
    validate(&check)?;
    if SettingsValues::from(&check) != SettingsValues::from(&config) {
        anyhow::bail!("Cannot safely update the configuration file");
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let permissions = fs::metadata(path)?.permissions();
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.as_file().set_permissions(permissions)?;
    temp.write_all(output.as_bytes())?;
    temp.as_file().sync_all()?;
    if revision(&fs::read_to_string(path)?) != expected_revision {
        anyhow::bail!("Configuration changed outside Settings. Reload before saving.");
    }
    temp.persist(path)
        .map_err(|_| anyhow::anyhow!("Could not replace the configuration file"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_config_must_exist_and_does_not_leak_invalid_content() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("missing.toml");
        assert!(load_existing(&path)
            .unwrap_err()
            .to_string()
            .contains("Could not read"));
        assert!(!path.exists());
        fs::write(&path, "credential = 'private-content'\n[broken\n").unwrap();
        let error = load_existing(&path).unwrap_err().to_string();
        assert!(error.contains("invalid TOML"));
        assert!(!error.contains("private-content"));
        assert!(load_existing(d.path()).is_err());
        assert!(load(d.path()).is_err());
        fs::write(&path, "[server]\nbind = '0.0.0.0'\n").unwrap();
        assert!(load_existing(&path).is_err());
    }

    #[test]
    fn storage_selection_is_validated_and_preserved_by_settings() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("config.toml");
        fs::write(&path, "[storage]\ndata_directory = 'work' # keep\n").unwrap();
        assert_eq!(
            load_existing(&path).unwrap().storage.data_directory,
            Some(PathBuf::from("work"))
        );
        let (mut settings, revision) = read_settings(&path).unwrap();
        settings.port_start = 43200;
        save_settings(&path, &revision, &settings).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("data_directory = 'work' # keep"));
        fs::write(&path, "[storage]\ndata_directory = ''\n").unwrap();
        assert!(load_existing(&path).is_err());
        fs::write(&path, "[storage]\ndata_directory = 42\n").unwrap();
        assert!(load_existing(&path).is_err());
    }
    #[test]
    fn edits_only_changed_fields_preserving_comments_and_unknown_content() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        let original = "# heading\n[server]\nport_start = 43100 # start comment\nport_end = 43999\n\n[privacy]\n# location\nconversation_log_directory = '/logs' # keep this\nlog_conversations = false\n\n[custom]\nanswer = 42 # unknown\n";
        fs::write(&p, original).unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        settings.port_start = 43200;
        settings.conversation_log_directory = None;
        save_settings(&p, &revision, &settings).unwrap();
        let result = fs::read_to_string(&p).unwrap();
        assert_eq!(
            result,
            original
                .replace("43100 # start", "43200 # start")
                .replace("'/logs' # keep", "\"\" # keep")
        );
        assert_eq!(read_settings(&p).unwrap().0, settings);
    }

    #[test]
    fn preserves_crlf_and_inline_tables() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        let text = "# heading\r\nserver = { port_start = 43100, port_end = 43999 } # keep\r\n";
        fs::write(&p, text).unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        settings.port_start = 43200;
        save_settings(&p, &revision, &settings).unwrap();
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            text.replace("43100", "43200")
        );
    }

    #[test]
    fn rejects_mixed_line_endings_without_writing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        let text = "# heading\r\n[server]\nport_start = 43100\n";
        fs::write(&p, text).unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        settings.port_start = 43200;
        assert!(save_settings(&p, &revision, &settings)
            .unwrap_err()
            .to_string()
            .contains("mixed line endings"));
        assert_eq!(fs::read_to_string(&p).unwrap(), text);
    }

    #[test]
    fn rejects_conflicts_invalid_values_and_invalid_files_without_writing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        fs::write(&p, "# initial\n[server]\n").unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        fs::write(&p, "# external comment\n[server]\n").unwrap();
        assert!(save_settings(&p, &revision, &settings)
            .unwrap_err()
            .to_string()
            .contains("changed outside"));
        let (_, revision) = read_settings(&p).unwrap();
        settings.port_start = 0;
        assert!(save_settings(&p, &revision, &settings).is_err());
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "# external comment\n[server]\n"
        );
        fs::write(&p, "[broken\n").unwrap();
        assert!(read_settings(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "[broken\n");
    }

    #[test]
    fn creates_missing_sections_and_round_trips_all_settings() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        fs::write(&p, "# kept\n").unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        settings.port_start = 43200;
        settings.port_end = 43299;
        settings.request_timeout_seconds = 42;
        settings.log_conversations = true;
        settings.auto_check_availability = false;
        settings.conversation_log_directory = Some(PathBuf::from("/logs"));
        settings.conversation_retention_days = 4;
        settings.conversation_max_file_mb = 20;
        settings.request_metadata_days = 7;
        save_settings(&p, &revision, &settings).unwrap();
        assert_eq!(read_settings(&p).unwrap().0, settings);
        let saved = fs::read_to_string(p).unwrap();
        assert!(saved.contains("# kept"));
        assert!(saved.contains("auto_check_availability = false"));
    }

    #[cfg(unix)]
    #[test]
    fn preserves_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        fs::write(&p, "# configuration\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
        let (mut settings, revision) = read_settings(&p).unwrap();
        settings.request_timeout_seconds = 123;
        save_settings(&p, &revision, &settings).unwrap();
        assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o640);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_without_replacing_it() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("target");
        let p = d.path().join("config.toml");
        fs::write(&target, "# original\n").unwrap();
        std::os::unix::fs::symlink(&target, &p).unwrap();
        let (settings, revision) = read_settings(&p).unwrap();
        assert!(save_settings(&p, &revision, &settings).is_err());
        assert!(fs::symlink_metadata(&p).unwrap().file_type().is_symlink());
    }

    #[test]
    fn creates_and_loads_config() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        let a = load(&p).unwrap();
        assert!(!a.privacy.log_conversations);
        assert!(a.server.auto_check_availability);
        assert_eq!(a.privacy.conversation_max_file_mb, 500);
        assert!(p.exists());
        let b = load(&p).unwrap();
        assert_eq!(b.server.port_start, 43100);
        assert_eq!(b.server.request_timeout_seconds, 1800);
        assert_eq!(b.privacy.conversation_max_file_mb, 500);
        fs::write(&p, "[privacy]\n").unwrap();
        let privacy = load(&p).unwrap().privacy;
        assert_eq!(privacy.conversation_max_file_mb, 500);
        assert!(load(&p).unwrap().server.auto_check_availability);
        fs::write(&p, "[privacy]\nconversation_max_file_mb = 10\n").unwrap();
        assert_eq!(load(&p).unwrap().privacy.conversation_max_file_mb, 10);
    }

    #[test]
    fn rejects_unsafe_or_invalid_server_settings() {
        let mut config = Config::default();
        config.server.bind = "0.0.0.0".into();
        assert!(validate(&config).is_err());
        config.server.bind = "127.0.0.1".into();
        config.server.port_start = 2;
        config.server.port_end = 1;
        assert!(validate(&config).is_err());
        config.server.port_start = 1;
        config.server.request_timeout_seconds = 0;
        assert!(validate(&config).is_err());
        config.server.request_timeout_seconds = 1;
        config.privacy.conversation_max_file_mb = 0;
        assert!(validate(&config).is_err());
        assert!(config_dir().ends_with("agenthub"));
    }
}
