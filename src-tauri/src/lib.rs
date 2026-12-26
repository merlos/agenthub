mod application_stats;
mod config;
mod conversation_log;
mod credential_vault;
mod credentials;
mod db;
mod model;
mod model_catalog;
mod provider_check_log;
mod provider_stats;
mod provider_status;
mod proxy;
mod storage;
mod terminal_log;

use db::Database;
use model::*;
use proxy::ProxyManager;
use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use serde::Serialize;
use std::sync::Arc;
use tauri::{Manager, State};
use uuid::Uuid;

struct AppState {
    db: Arc<Database>,
    proxy: Arc<ProxyManager>,
    config_path: std::path::PathBuf,
    data_directory: std::path::PathBuf,
    default_data_directory: std::path::PathBuf,
    profile_id: String,
    #[cfg(test)]
    credential_service: String,
    credentials: Arc<credentials::CredentialManager>,
    config: config::Config,
    settings_lock: std::sync::Mutex<()>,
    provider_statuses: provider_status::ProviderStatuses,
    _instance_lock: std::fs::File,
}

fn initialize(
    terminal_log: bool,
    selected_config: Option<std::path::PathBuf>,
) -> anyhow::Result<AppState> {
    let directory = config::config_dir();
    initialize_at(
        terminal_log,
        selected_config,
        &directory,
        &storage::data_dir()?,
    )
}

fn initialize_at(
    terminal_log: bool,
    selected_config: Option<std::path::PathBuf>,
    directory: &std::path::Path,
    default_data_directory: &std::path::Path,
) -> anyhow::Result<AppState> {
    let explicit = selected_config.is_some();
    let config_path =
        std::path::absolute(selected_config.unwrap_or_else(|| directory.join("config.toml")))?;
    let config = if explicit {
        config::load_existing(&config_path)?
    } else {
        config::load(&config_path)?
    };
    let selected_directory =
        storage::resolve_data_directory(&config, &config_path, default_data_directory);
    let profile = storage::open_profile(&selected_directory, default_data_directory)?;
    let data_directory = profile.directory;
    if profile.is_default_location {
        storage::prepare(
            directory,
            &data_directory,
            config.privacy.conversation_log_directory.is_none(),
        )?;
    }
    let db = Arc::new(Database::open(&data_directory.join("agenthub.db"))?);
    let credentials = Arc::new(
        credentials::CredentialManager::new(
            profile.credential_service.clone(),
            profile.id.clone(),
            &data_directory,
        )
        .map_err(anyhow::Error::msg)?,
    );
    let proxy = Arc::new(ProxyManager::with_terminal_log(
        db.clone(),
        config.clone(),
        &data_directory,
        terminal_log,
        credentials.clone(),
    ));
    Ok(AppState {
        db,
        proxy,
        config_path,
        data_directory,
        default_data_directory: default_data_directory.to_path_buf(),
        profile_id: profile.id,
        #[cfg(test)]
        credential_service: profile.credential_service,
        credentials,
        config,
        settings_lock: std::sync::Mutex::new(()),
        provider_statuses: provider_status::ProviderStatuses::default(),
        _instance_lock: profile.lock,
    })
}

type Result<T> = std::result::Result<T, String>;

fn safe_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderView {
    #[serde(flatten)]
    provider: Provider,
    credential_state: &'static str,
}

fn provider_view(
    db: &Database,
    credentials: &credentials::CredentialManager,
    mut provider: Provider,
) -> ProviderView {
    let result = if matches!(provider.kind.as_str(), "ollama" | "compatible")
        && db.is_anonymous_provider(&provider.id).unwrap_or(false)
    {
        Ok(None)
    } else {
        credentials.get(&provider.id)
    };
    let credential_state = match result {
        Ok(Some(_)) => {
            provider.has_secret = true;
            "available"
        }
        Ok(None) => {
            provider.has_secret = false;
            "missing"
        }
        Err(_) => {
            provider.has_secret = false;
            "inaccessible"
        }
    };
    ProviderView {
        provider,
        credential_state,
    }
}

#[tauri::command]
async fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderView>> {
    let providers = state.db.providers().map_err(safe_error)?;
    let db = state.db.clone();
    let credentials = state.credentials.clone();
    tokio::task::spawn_blocking(move || {
        providers
            .into_iter()
            .map(|provider| provider_view(&db, &credentials, provider))
            .collect()
    })
    .await
    .map_err(|_| "Credential storage operation failed".to_string())
}

#[tauri::command]
async fn save_provider(
    state: State<'_, AppState>,
    provider: ProviderInput,
) -> Result<ProviderView> {
    validate_provider(&provider)?;
    if state
        .db
        .providers()
        .map_err(safe_error)?
        .iter()
        .any(|existing| {
            existing.id != provider.id && existing.prefix.eq_ignore_ascii_case(&provider.prefix)
        })
    {
        return Err("This prefix is already used by another provider".into());
    }
    let is_new = provider.id.is_empty();
    let has_new_key = provider.api_key.as_ref().is_some_and(|key| !key.is_empty());
    let anonymous =
        is_new && !has_new_key && matches!(provider.kind.as_str(), "ollama" | "compatible");
    let id = if is_new {
        Uuid::new_v4().to_string()
    } else {
        provider.id
    };
    // A key update can succeed even if saving the database row later fails.
    state.provider_statuses.invalidate(&id);
    if let Some(key) = provider.api_key.filter(|key| !key.is_empty()) {
        // Clear anonymous mode before writing a key, so a failed write cannot cause
        // later requests to silently omit authentication.
        if !is_new {
            state
                .db
                .set_anonymous_provider(&id, false)
                .map_err(safe_error)?;
        }
        let credentials = state.credentials.clone();
        let credential_id = id.clone();
        tokio::task::spawn_blocking(move || credentials.set(&credential_id, &key))
            .await
            .map_err(|_| "Credential storage operation failed".to_string())??;
    }
    let row = Provider {
        id: id.clone(),
        name: provider.name.trim().to_string(),
        kind: provider.kind,
        base_url: provider.base_url.trim_end_matches('/').to_string(),
        default_model: provider.default_model.trim().to_string(),
        prefix: provider.prefix,
        is_default: provider.is_default,
        has_secret: false,
    };
    state.db.save_provider(&row).map_err(safe_error)?;
    if anonymous {
        state
            .db
            .set_anonymous_provider(&id, true)
            .map_err(safe_error)?;
    }
    state.proxy.catalog.invalidate(&id);
    state.provider_statuses.invalidate(&id);
    let saved = state
        .db
        .provider(&id)
        .map_err(safe_error)?
        .ok_or_else(|| "Provider was not saved".to_string())?;
    let db = state.db.clone();
    let credentials = state.credentials.clone();
    tokio::task::spawn_blocking(move || provider_view(&db, &credentials, saved))
        .await
        .map_err(|_| "Credential storage operation failed".to_string())
}

#[tauri::command]
async fn list_provider_models(
    state: State<'_, AppState>,
    provider: ProviderInput,
    refresh: Option<bool>,
) -> Result<Vec<String>> {
    validate_provider_connection(&provider)?;
    let key = if let Some(key) = provider.api_key.as_deref().filter(|key| !key.is_empty()) {
        key.to_owned()
    } else if provider.id.is_empty()
        || (matches!(provider.kind.as_str(), "ollama" | "compatible")
            && state
                .db
                .is_anonymous_provider(&provider.id)
                .map_err(safe_error)?)
    {
        String::new()
    } else {
        let credentials = state.credentials.clone();
        let id = provider.id.clone();
        tokio::task::spawn_blocking(move || credentials.get(&id))
            .await
            .map_err(|_| "Credential storage operation failed".to_string())??
            .unwrap_or_default()
    };
    if key.is_empty() && !matches!(provider.kind.as_str(), "ollama" | "compatible") {
        return Err("Enter an API key before loading models".into());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| "Could not initialize the provider connection".to_string())?;
    if provider.id.is_empty() || provider.api_key.as_ref().is_some_and(|key| !key.is_empty()) {
        return proxy::discover_models(&client, &provider.kind, &provider.base_url, &key).await;
    }
    let row = Provider {
        id: provider.id,
        name: provider.name,
        kind: provider.kind,
        base_url: provider.base_url,
        default_model: provider.default_model,
        prefix: provider.prefix,
        is_default: provider.is_default,
        has_secret: !key.is_empty(),
    };
    state
        .proxy
        .catalog
        .models(&client, &row, &key, refresh.unwrap_or(false))
        .await
}

#[tauri::command]
fn list_provider_statuses(state: State<AppState>) -> Vec<provider_status::ProviderStatus> {
    state.provider_statuses.list()
}

#[tauri::command]
async fn check_provider_status(
    state: State<'_, AppState>,
    id: String,
) -> Result<provider_status::ProviderStatus> {
    let generation = state
        .provider_statuses
        .begin(&id)
        .ok_or_else(|| "A check is already running for this provider".to_string())?;
    let started = std::time::Instant::now();
    let result = match state.db.provider(&id) {
        Ok(Some(provider)) => {
            let credentials = state.credentials.clone();
            let credential_id = id.clone();
            let key_result = if matches!(provider.kind.as_str(), "ollama" | "compatible")
                && state.db.is_anonymous_provider(&id).unwrap_or(false)
            {
                Ok(Ok(None))
            } else {
                tokio::task::spawn_blocking(move || credentials.get(&credential_id)).await
            };
            let key = match key_result {
                Ok(Ok(key)) => key.unwrap_or_default(),
                _ => {
                    return state.provider_statuses.finish(&id, generation, Err((None, "Credential storage is locked or unavailable. Check credential storage in Agenthub.")))
                        .ok_or_else(|| "The provider changed while the check was running. Check again.".to_string());
                }
            };
            let result = match reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()
            {
                Ok(client) => proxy::check_provider(&client, &provider, &key).await,
                Err(_) => Err((None, "Could not initialize the provider connection.")),
            };
            if let Err((http_status, detail)) = &result {
                if let Err(error) = provider_check_log::log_failure(
                    &state.data_directory,
                    &provider,
                    *http_status,
                    detail,
                    started,
                ) {
                    eprintln!("Could not write provider check diagnostic: {error}");
                }
            }
            result
        }
        Ok(None) => Err((None, "The provider no longer exists.")),
        Err(_) => Err((None, "Could not load the provider configuration.")),
    };
    state
        .provider_statuses
        .finish(&id, generation, result)
        .ok_or_else(|| "The provider changed while the check was running. Check again.".to_string())
}

#[tauri::command]
async fn delete_provider(state: State<'_, AppState>, id: String) -> Result<()> {
    if !state.db.is_anonymous_provider(&id).map_err(safe_error)? {
        let credentials = state.credentials.clone();
        let credential_id = id.clone();
        tokio::task::spawn_blocking(move || credentials.delete(&credential_id))
            .await
            .map_err(|_| "Credential storage operation failed".to_string())??;
    }
    state.db.delete_provider(&id).map_err(safe_error)?;
    state.proxy.catalog.invalidate(&id);
    state.provider_statuses.invalidate(&id);
    Ok(())
}

#[tauri::command]
fn set_default_provider(state: State<AppState>, id: String) -> Result<()> {
    state.db.set_default(&id).map_err(safe_error)
}

#[tauri::command]
fn list_applications(state: State<AppState>) -> Result<Vec<Application>> {
    state.db.applications().map_err(safe_error)
}

#[tauri::command]
async fn save_application(
    state: State<'_, AppState>,
    application: ApplicationInput,
) -> Result<Application> {
    if application.name.trim().is_empty() {
        return Err("Application name is required".into());
    }
    let existing = match application.id.as_deref() {
        Some(id) => state.db.application(id).map_err(safe_error)?,
        None => None,
    };
    let available = state
        .db
        .providers()
        .map_err(safe_error)?
        .into_iter()
        .map(|provider| provider.id)
        .collect();
    let retained = existing
        .as_ref()
        .map(|app| {
            app.providers
                .iter()
                .map(|provider| provider.provider_id.clone())
                .chain(app.provider_id.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut row = if let Some(mut current) = existing.clone() {
        current.name = application.name.trim().to_string();
        current.provider_id = application.provider_id;
        current.enabled = application.enabled.unwrap_or(current.enabled);
        current
    } else {
        Application {
            id: Uuid::new_v4().to_string(),
            name: application.name.trim().to_string(),
            port: state.proxy.free_port().await.map_err(safe_error)?,
            api_key: random_key(),
            provider_id: application.provider_id,
            enabled: application.enabled.unwrap_or(true),
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
            providers: vec![],
        }
    };
    if let Some(access) = application.model_access {
        row.model_access = access;
    }
    if let Some(models) = application.allowed_models {
        row.allowed_models = models;
    }
    row.allowed_models = normalize_model_selection(row.allowed_models)?;
    apply_provider_selection(&mut row, application.providers, &available, &retained)?;
    state.db.save_application(&row).map_err(safe_error)?;
    if row.enabled {
        if let Err(error) = state.proxy.start(row.clone()).await {
            if let Some(previous) = existing {
                let _ = state.db.save_application(&previous);
                let _ = state.proxy.start(previous).await;
            } else {
                let _ = state.db.delete_application(&row.id);
            }
            return Err(format!("Could not start the local endpoint: {error}"));
        }
    } else {
        state.proxy.stop(&row.id).await;
    }
    Ok(row)
}

fn apply_provider_selection(
    row: &mut Application,
    providers: Option<Vec<ApplicationProvider>>,
    available: &std::collections::HashSet<String>,
    retained: &std::collections::HashSet<String>,
) -> Result<()> {
    if let Some(providers) = providers {
        row.providers = providers;
    } else if row.providers.len() <= 1
        && !row.providers.iter().any(|provider| {
            retained.contains(&provider.provider_id) && !available.contains(&provider.provider_id)
        })
    {
        // Older IPC clients can still switch between a pinned and global provider.
        row.providers = row
            .provider_id
            .iter()
            .map(|id| ApplicationProvider {
                provider_id: id.clone(),
                model_access: row.model_access,
                allowed_models: row.allowed_models.clone(),
            })
            .collect();
    }
    let mut seen = std::collections::HashSet::new();
    for provider in &mut row.providers {
        if !seen.insert(provider.provider_id.clone()) {
            return Err("Each provider can only be selected once".into());
        }
        // Existing unavailable bindings can be retained while stopping or editing
        // an app. They must never silently become a global-default connection.
        if !available.contains(&provider.provider_id) && !retained.contains(&provider.provider_id) {
            return Err(
                "A selected provider no longer exists. Remove it or choose another provider".into(),
            );
        }
        provider.allowed_models =
            normalize_model_selection(std::mem::take(&mut provider.allowed_models))?;
    }
    row.provider_id = row
        .providers
        .first()
        .filter(|_| row.providers.len() == 1)
        .map(|provider| provider.provider_id.clone());
    // SQLite's legacy provider FK cannot reference deleted providers; the
    // application_providers binding retains their identity instead.
    if row
        .provider_id
        .as_ref()
        .is_some_and(|id| !available.contains(id))
    {
        row.provider_id = None;
    }
    Ok(())
}

fn normalize_model_selection(mut models: Vec<String>) -> Result<Vec<String>> {
    if models.iter().any(|model| model.trim().is_empty()) {
        return Err("Enabled model IDs cannot be empty".into());
    }
    models.sort();
    models.dedup();
    Ok(models)
}

#[tauri::command]
async fn delete_application(state: State<'_, AppState>, id: String) -> Result<()> {
    state.proxy.stop(&id).await;
    state.db.delete_application(&id).map_err(safe_error)
}

#[tauri::command]
async fn regenerate_application_key(state: State<'_, AppState>, id: String) -> Result<Application> {
    let mut application = state
        .db
        .application(&id)
        .map_err(safe_error)?
        .ok_or_else(|| "Application not found".to_string())?;
    let previous = application.clone();
    application.api_key = random_key();
    state
        .db
        .save_application(&application)
        .map_err(safe_error)?;
    if application.enabled {
        if let Err(error) = state.proxy.start(application.clone()).await {
            let _ = state.db.save_application(&previous);
            let _ = state.proxy.start(previous).await;
            return Err(format!("Could not restart the local endpoint: {error}"));
        }
    }
    Ok(application)
}

#[tauri::command]
fn dashboard_stats(state: State<AppState>) -> Result<DashboardStats> {
    state.db.stats().map_err(safe_error)
}

#[tauri::command]
fn list_provider_usage(state: State<AppState>) -> Result<Vec<ProviderUsage>> {
    state.db.provider_usage().map_err(safe_error)
}

#[tauri::command]
fn provider_stats(state: State<AppState>, id: String) -> Result<ProviderStats> {
    state.db.provider_stats(&id).map_err(safe_error)
}

#[tauri::command]
fn application_stats(state: State<AppState>, id: String) -> Result<ApplicationStats> {
    state.db.application_stats(&id).map_err(safe_error)
}

#[tauri::command]
fn set_provider_billing_start_day(state: State<AppState>, id: String, day: u32) -> Result<()> {
    state.db.set_billing_start_day(&id, day).map_err(safe_error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    config_path: String,
    profile_id: String,
    saved_data_directory: String,
    default_conversation_log_path: String,
    statistics_directory: String,
    active: config::SettingsValues,
    saved: config::SettingsValues,
    revision: String,
}

fn settings_snapshot(state: &AppState) -> Result<Settings> {
    let (saved_config, revision) = config::read_snapshot(&state.config_path).map_err(safe_error)?;
    let saved_data_directory = storage::resolve_data_directory(
        &saved_config,
        &state.config_path,
        &state.default_data_directory,
    );
    let saved_data_directory =
        std::fs::canonicalize(&saved_data_directory).unwrap_or(saved_data_directory);
    Ok(Settings {
        config_path: state.config_path.display().to_string(),
        profile_id: state.profile_id.clone(),
        saved_data_directory: saved_data_directory.display().to_string(),
        default_conversation_log_path: state
            .data_directory
            .join("conversations")
            .display()
            .to_string(),
        statistics_directory: state.data_directory.display().to_string(),
        active: config::SettingsValues::from(&state.config),
        saved: config::SettingsValues::from(&saved_config),
        revision,
    })
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Result<Settings> {
    let _guard = state
        .settings_lock
        .lock()
        .map_err(|_| "Settings are unavailable")?;
    settings_snapshot(&state)
}

#[tauri::command]
fn save_settings(
    state: State<AppState>,
    revision: String,
    settings: config::SettingsValues,
) -> Result<Settings> {
    let _guard = state
        .settings_lock
        .lock()
        .map_err(|_| "Settings are unavailable")?;
    config::save_settings(&state.config_path, &revision, &settings).map_err(safe_error)?;
    settings_snapshot(&state)
}

fn validate_provider(provider: &ProviderInput) -> Result<()> {
    validate_provider_connection(provider)?;
    validate_prefix(&provider.prefix)?;
    if provider.default_model.trim().is_empty() {
        return Err("Default model is required".into());
    }
    Ok(())
}

fn validate_provider_connection(provider: &ProviderInput) -> Result<()> {
    const KINDS: &[&str] = &[
        "openai",
        "anthropic",
        "google",
        "azure",
        "aws",
        "openrouter",
        "deepseek",
        "ollama",
        "compatible",
    ];
    if provider.name.trim().is_empty() {
        return Err("Provider name is required".into());
    }
    if !KINDS.contains(&provider.kind.as_str()) {
        return Err("Unsupported provider type".into());
    }
    if !provider.base_url.starts_with("https://")
        && !provider.base_url.starts_with("http://127.0.0.1")
        && !provider.base_url.starts_with("http://localhost")
        && !provider.base_url.starts_with("http://[::1]")
    {
        return Err("Provider URL must use HTTPS or a loopback HTTP address".into());
    }
    Ok(())
}

fn random_key() -> String {
    format!(
        "ah_{}",
        OsRng
            .sample_iter(&Alphanumeric)
            .take(40)
            .map(char::from)
            .collect::<String>()
    )
}

fn invalidate_credentials(state: &AppState) -> Result<()> {
    for provider in state.db.providers().map_err(safe_error)? {
        state.proxy.catalog.invalidate(&provider.id);
        state.provider_statuses.invalidate(&provider.id);
    }
    Ok(())
}

#[tauri::command]
fn credential_storage_status(state: State<AppState>) -> credentials::StorageStatus {
    state.credentials.status()
}

#[tauri::command]
async fn verify_os_keyring(state: State<'_, AppState>) -> Result<credentials::StorageStatus> {
    let credentials = state.credentials.clone();
    tokio::task::spawn_blocking(move || credentials.verify())
        .await
        .map_err(|_| "Credential storage operation failed".to_string())?
}

#[tauri::command]
async fn create_local_vault(
    state: State<'_, AppState>,
    password: String,
    reset: bool,
) -> Result<credentials::StorageStatus> {
    let credentials = state.credentials.clone();
    let result = tokio::task::spawn_blocking(move || credentials.create_vault(password, reset))
        .await
        .map_err(|_| "Credential storage operation failed".to_string())??;
    invalidate_credentials(&state)?;
    Ok(result)
}

#[tauri::command]
async fn unlock_local_vault(
    state: State<'_, AppState>,
    password: String,
) -> Result<credentials::StorageStatus> {
    let credentials = state.credentials.clone();
    let result = tokio::task::spawn_blocking(move || credentials.unlock(password))
        .await
        .map_err(|_| "Credential storage operation failed".to_string())??;
    invalidate_credentials(&state)?;
    Ok(result)
}

#[tauri::command]
async fn lock_local_vault(state: State<'_, AppState>) -> Result<credentials::StorageStatus> {
    let credentials = state.credentials.clone();
    let result = tokio::task::spawn_blocking(move || credentials.lock())
        .await
        .map_err(|_| "Credential storage operation failed".to_string())??;
    invalidate_credentials(&state)?;
    Ok(result)
}

#[tauri::command]
async fn select_os_keyring(state: State<'_, AppState>) -> Result<credentials::StorageStatus> {
    let credentials = state.credentials.clone();
    let result = tokio::task::spawn_blocking(move || credentials.select_keyring())
        .await
        .map_err(|_| "Credential storage operation failed".to_string())??;
    invalidate_credentials(&state)?;
    Ok(result)
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn run_headless(config_path: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    let state = initialize(true, config_path)?;
    if state.credentials.status().backend == "localVault" {
        anyhow::bail!("This profile uses a local vault, which cannot be unlocked in headless mode. Select OS keyring storage in the desktop app before running headless.");
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let applications = state.proxy.start_all().await?;
        if applications.is_empty() {
            anyhow::bail!("No enabled applications. Configure and enable an application in the desktop app first.");
        }
        for app in applications {
            let bind = if state.config.server.bind.contains(':') {
                format!("[{}]", state.config.server.bind)
            } else {
                state.config.server.bind.clone()
            };
            println!("Listening: {} on {}:{}", terminal_log::clean(&app.name), bind, app.port);
        }
        println!("Agenthub is running headless. Press Ctrl+C to stop.");
        shutdown_signal().await?;
        println!("Stopping Agenthub...");
        if tokio::time::timeout(std::time::Duration::from_secs(10), state.proxy.stop_all()).await.is_err() {
            eprintln!("Shutdown timed out; active requests will be interrupted.");
        }
        Ok(())
    })
}

async fn shutdown_signal() -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => (),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

pub fn run(config_path: Option<std::path::PathBuf>) {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let state = initialize(false, config_path)?;
            let startup = state.proxy.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = startup.start_all_best_effort().await {
                    eprintln!("Agenthub startup failed: {error}");
                }
            });
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            credential_storage_status,
            verify_os_keyring,
            create_local_vault,
            unlock_local_vault,
            lock_local_vault,
            select_os_keyring,
            list_providers,
            save_provider,
            list_provider_models,
            list_provider_statuses,
            check_provider_status,
            delete_provider,
            set_default_provider,
            list_applications,
            save_application,
            delete_application,
            regenerate_application_key,
            dashboard_stats,
            list_provider_usage,
            provider_stats,
            application_stats,
            set_provider_billing_start_day,
            get_settings,
            save_settings
        ])
        .run(tauri::generate_context!())
        .expect("failed to run agenthub");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_defaults_preserve_storage_and_profile_and_take_an_exclusive_lock() {
        let d = tempfile::tempdir().unwrap();
        let config_directory = d.path().join("config");
        let data_directory = d.path().join("default");
        let state = initialize_at(false, None, &config_directory, &data_directory).unwrap();
        assert_eq!(state.profile_id, "default");
        assert_eq!(state.credential_service, "agenthub");
        assert_eq!(
            state.data_directory,
            std::fs::canonicalize(&data_directory).unwrap()
        );
        assert!(config_directory.join("config.toml").exists());
        assert!(initialize_at(true, None, &config_directory, &data_directory).is_err());
        let snapshot = settings_snapshot(&state).unwrap();
        assert_eq!(snapshot.profile_id, "default");
        assert_eq!(snapshot.saved_data_directory, snapshot.statistics_directory);
    }

    #[test]
    fn explicit_profiles_are_empty_isolated_and_skip_legacy_migration() {
        let d = tempfile::tempdir().unwrap();
        let config_directory = d.path().join("config");
        std::fs::create_dir(&config_directory).unwrap();
        let default_data = d.path().join("default");
        // An unrelated neighboring legacy database must never be imported into a new profile.
        std::fs::write(config_directory.join("agenthub.db"), "not a database").unwrap();
        let work_config = config_directory.join("work.toml");
        std::fs::write(&work_config, "[storage]\ndata_directory = '../work'\n[server]\nport_start = 43200\nport_end = 43299\n").unwrap();
        let work = initialize_at(
            false,
            Some(work_config.clone()),
            &config_directory,
            &default_data,
        )
        .unwrap();
        assert_eq!(work.config.server.port_start, 43200);
        assert_eq!(
            work.data_directory,
            std::fs::canonicalize(d.path().join("work")).unwrap()
        );
        assert!(work.db.providers().unwrap().is_empty());
        assert!(work.db.applications().unwrap().is_empty());
        assert!(!default_data.exists());
        let personal_config = config_directory.join("personal.toml");
        std::fs::write(
            &personal_config,
            "[storage]\ndata_directory = '../personal'\n",
        )
        .unwrap();
        let personal = initialize_at(
            true,
            Some(personal_config),
            &config_directory,
            &default_data,
        )
        .unwrap();
        assert_ne!(work.profile_id, personal.profile_id);
        assert_ne!(work.credential_service, personal.credential_service);
        let provider = Provider {
            id: "p".into(),
            name: "Work".into(),
            kind: "compatible".into(),
            prefix: "work".into(),
            base_url: "http://127.0.0.1:1234".into(),
            default_model: "model".into(),
            is_default: true,
            has_secret: false,
        };
        work.db.save_provider(&provider).unwrap();
        assert_eq!(work.db.providers().unwrap().len(), 1);
        assert!(personal.db.providers().unwrap().is_empty());
        // A manual folder edit is shown as pending, but Settings still targets the selected file.
        std::fs::write(&work_config, "[storage]\ndata_directory = '../next'\n").unwrap();
        let snapshot = settings_snapshot(&work).unwrap();
        assert_eq!(
            snapshot.saved_data_directory,
            config_directory.join("../next").display().to_string()
        );
        assert_ne!(snapshot.saved_data_directory, snapshot.statistics_directory);
        config::save_settings(&work.config_path, &snapshot.revision, &snapshot.saved).unwrap();
        assert!(!config_directory.join("config.toml").exists());
        assert!(!d.path().join("next").exists());
    }

    #[test]
    fn explicit_missing_config_fails_before_initializing_storage() {
        let d = tempfile::tempdir().unwrap();
        let data_directory = d.path().join("data");
        let path = d.path().join("missing.toml");
        assert!(initialize_at(false, Some(path.clone()), d.path(), &data_directory).is_err());
        assert!(!path.exists());
        assert!(!data_directory.exists());
    }

    #[test]
    fn app_version_matches_package_version() {
        assert_eq!(app_version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn settings_snapshot_reports_data_directories_and_rotation_default() {
        let d = tempfile::tempdir().unwrap();
        let config_path = d.path().join("config.toml");
        let config = config::load(&config_path).unwrap();
        let data_directory = d.path().join("data");
        std::fs::create_dir(&data_directory).unwrap();
        let db = Arc::new(Database::open(&data_directory.join("agenthub.db")).unwrap());
        let proxy = Arc::new(ProxyManager::new(
            db.clone(),
            config.clone(),
            &data_directory,
        ));
        let state = AppState {
            db,
            proxy,
            config_path,
            data_directory: data_directory.clone(),
            default_data_directory: data_directory.clone(),
            profile_id: "default".into(),
            credential_service: "agenthub".into(),
            credentials: Arc::new(
                credentials::CredentialManager::new(
                    "agenthub".into(),
                    "default".into(),
                    &data_directory,
                )
                .unwrap(),
            ),
            config,
            settings_lock: std::sync::Mutex::new(()),
            provider_statuses: provider_status::ProviderStatuses::default(),
            _instance_lock: tempfile::tempfile().unwrap(),
        };
        let snapshot = settings_snapshot(&state).unwrap();
        assert_eq!(
            snapshot.statistics_directory,
            data_directory.display().to_string()
        );
        assert_eq!(
            snapshot.default_conversation_log_path,
            data_directory.join("conversations").display().to_string()
        );
        assert_eq!(snapshot.saved.conversation_max_file_mb, 500);
        assert_eq!(snapshot.active.conversation_max_file_mb, 500);
        assert!(snapshot.saved.auto_check_availability);
        assert!(snapshot.active.auto_check_availability);
    }

    #[test]
    fn validates_and_normalizes_application_provider_selections() {
        let available = std::collections::HashSet::from(["p1".into(), "p2".into()]);
        let mut row = Application {
            id: "a".into(),
            name: "Client".into(),
            port: 43100,
            api_key: "unchanged".into(),
            provider_id: Some("p1".into()),
            enabled: true,
            model_access: ModelAccess::Selected,
            allowed_models: vec!["one".into(), "one".into()],
            providers: vec![],
        };
        let retained = std::collections::HashSet::new();
        apply_provider_selection(&mut row, None, &available, &retained).unwrap();
        assert_eq!(row.providers[0].allowed_models, vec!["one"]);
        row.provider_id = Some("p2".into());
        apply_provider_selection(&mut row, None, &available, &retained).unwrap();
        assert_eq!(row.providers[0].provider_id, "p2");
        row.provider_id = None;
        apply_provider_selection(&mut row, None, &available, &retained).unwrap();
        assert!(row.providers.is_empty());
        let policy = ApplicationProvider {
            provider_id: "p1".into(),
            model_access: ModelAccess::All,
            allowed_models: vec![],
        };
        let second = ApplicationProvider {
            provider_id: "p2".into(),
            ..policy.clone()
        };
        apply_provider_selection(
            &mut row,
            Some(vec![policy.clone(), second.clone()]),
            &available,
            &retained,
        )
        .unwrap();
        assert!(row.provider_id.is_none());
        apply_provider_selection(&mut row, None, &available, &retained).unwrap();
        assert_eq!(row.providers.len(), 2);
        assert!(apply_provider_selection(
            &mut row,
            Some(vec![policy.clone(), policy.clone()]),
            &available,
            &retained
        )
        .is_err());
        let missing = ApplicationProvider {
            provider_id: "deleted".into(),
            ..policy.clone()
        };
        assert!(apply_provider_selection(
            &mut row,
            Some(vec![missing.clone()]),
            &available,
            &retained
        )
        .is_err());
        apply_provider_selection(
            &mut row,
            Some(vec![missing]),
            &available,
            &std::collections::HashSet::from(["deleted".into()]),
        )
        .unwrap();
        assert!(row.provider_id.is_none());
        assert_eq!(row.providers[0].provider_id, "deleted");
        apply_provider_selection(
            &mut row,
            None,
            &available,
            &std::collections::HashSet::from(["deleted".into()]),
        )
        .unwrap();
        assert_eq!(row.providers[0].provider_id, "deleted");
        assert!(apply_provider_selection(
            &mut row,
            Some(vec![ApplicationProvider {
                allowed_models: vec![" ".into()],
                ..second
            }]),
            &available,
            &retained
        )
        .is_err());
        apply_provider_selection(&mut row, Some(vec![]), &available, &retained).unwrap();
        assert!(row.providers.is_empty());
    }

    #[test]
    fn normalizes_model_selection_and_validates_access_inputs() {
        assert!(normalize_model_selection(vec![]).unwrap().is_empty());
        assert_eq!(
            normalize_model_selection(vec!["two".into(), "one".into(), "two".into()]).unwrap(),
            vec!["one", "two"]
        );
        for model in ["", " ", "\n"] {
            assert!(normalize_model_selection(vec![model.into()]).is_err());
        }
        for mode in ["defaultOnly", "selected", "all"] {
            let input: ApplicationInput = serde_json::from_value(serde_json::json!({
                "name":"Test", "modelAccess":mode, "allowedModels":["one"]
            }))
            .unwrap();
            assert_eq!(
                serde_json::to_value(input.model_access.unwrap()).unwrap(),
                mode
            );
            assert_eq!(input.allowed_models.unwrap(), vec!["one"]);
        }
        let input: ApplicationInput =
            serde_json::from_value(serde_json::json!({"name":"Test"})).unwrap();
        assert!(input.model_access.is_none());
        assert!(input.allowed_models.is_none());
        assert!(
            serde_json::from_value::<ApplicationInput>(serde_json::json!({
                "name":"Test","modelAccess":"unknown"
            }))
            .is_err()
        );
    }

    #[test]
    fn keys_are_unique_and_well_formed() {
        let first = random_key();
        let second = random_key();
        assert!(first.starts_with("ah_"));
        assert_eq!(first.len(), 43);
        assert_ne!(first, second);
    }

    #[test]
    fn validates_provider_inputs() {
        let mut provider = ProviderInput {
            id: String::new(),
            name: "Local".into(),
            kind: "compatible".into(),
            base_url: "http://localhost:11434/v1".into(),
            default_model: "model".into(),
            prefix: "local".into(),
            is_default: false,
            api_key: None,
        };
        assert!(validate_provider(&provider).is_ok());
        provider.kind = "ollama".into();
        assert!(validate_provider(&provider).is_ok());
        provider.base_url = "http://example.com".into();
        assert!(validate_provider(&provider).is_err());
        provider.base_url = "https://example.com".into();
        provider.kind = "unknown".into();
        assert!(validate_provider(&provider).is_err());
    }

    #[test]
    fn parses_provider_model_lists() {
        assert_eq!(
            proxy::parse_provider_models(&serde_json::json!({
                "data": [{"id":"z-model"}, {"id":"a-model"}, {"id":"a-model"}]
            })),
            vec!["a-model", "z-model"]
        );
        assert_eq!(
            proxy::parse_provider_models(&serde_json::json!({
                "models": [{"name":"models/gemini-flash"}]
            })),
            vec!["gemini-flash"]
        );
        assert!(proxy::parse_provider_models(&serde_json::json!({})).is_empty());
    }
}
