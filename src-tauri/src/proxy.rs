use crate::{
    config::Config,
    conversation_log::ConversationLogger,
    credentials::CredentialManager,
    db::Database,
    model::{Application, ApplicationProvider, ModelAccess, Provider, RequestRecord},
    model_catalog::ModelCatalog,
    terminal_log::RequestTrace,
};
use axum::{
    body::{Body, Bytes},
    extract::{OriginalUri, Request, State},
    http::{HeaderMap, Method, StatusCode},
    middleware::{self, Next},
    response::Response,
    Extension, Router,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct HandlerState {
    app_id: String,
    credentials: Arc<CredentialManager>,
    db: Arc<Database>,
    client: reqwest::Client,
    conversations: ConversationLogger,
    catalog: Arc<ModelCatalog>,
    trace: Option<Arc<RequestTrace>>,
}

pub(crate) fn parse_provider_models(body: &Value) -> Vec<String> {
    let mut models = body
        .get("data")
        .or_else(|| body.get("models"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| {
            model
                .get("id")
                .or_else(|| model.get("name"))
                .and_then(Value::as_str)
        })
        .filter(|name| !name.is_empty())
        .map(|name| name.strip_prefix("models/").unwrap_or(name).to_string())
        .collect::<Vec<_>>();
    models.sort();
    models.dedup();
    models
}

pub(crate) async fn discover_models(
    client: &reqwest::Client,
    kind: &str,
    base_url: &str,
    key: &str,
) -> Result<Vec<String>, String> {
    let base = base_url.trim_end_matches('/');
    let url = match kind {
        "azure" => format!("{base}/openai/models?api-version=2024-10-21"),
        _ => format!("{base}/models"),
    };
    let mut models = Vec::new();
    let mut cursor = None;
    for _ in 0..100 {
        let mut request = client.get(&url).timeout(std::time::Duration::from_secs(15));
        request = match kind {
            "azure" => request.header("api-key", key),
            "anthropic" => request
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01"),
            "google" => request.query(&[("key", key)]),
            _ if !key.is_empty() => request.bearer_auth(key),
            _ => request,
        };
        if let Some(cursor) = &cursor {
            request = request.query(&[(
                if kind == "google" {
                    "pageToken"
                } else {
                    "after_id"
                },
                cursor,
            )]);
        }
        let response = request
            .send()
            .await
            .map_err(|_| "Could not connect to the provider model endpoint".to_string())?;
        if !response.status().is_success() {
            return Err(format!(
                "The provider model endpoint returned status {}",
                response.status().as_u16()
            ));
        }
        let body: Value = response
            .json()
            .await
            .map_err(|_| "The provider returned an invalid model list".to_string())?;
        models.extend(parse_provider_models(&body));
        cursor = match kind {
            "google" => body
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::to_owned),
            "anthropic" if body.get("has_more").and_then(Value::as_bool) == Some(true) => Some(
                body.get("last_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "The provider returned an invalid model page".to_string())?
                    .to_owned(),
            ),
            _ => None,
        };
        if cursor.is_none() {
            models.sort();
            models.dedup();
            return if models.is_empty() {
                Err("The provider returned no models".into())
            } else {
                Ok(models)
            };
        }
    }
    Err("The provider returned too many model pages".into())
}

async fn enabled_models(
    state: &HandlerState,
    application: &Application,
    provider: &Provider,
    key: &str,
) -> Result<Vec<String>, ProxyError> {
    match application.model_access {
        ModelAccess::DefaultOnly => Ok(vec![provider.default_model.clone()]),
        ModelAccess::Selected => Ok(application.allowed_models.clone()),
        ModelAccess::All => state
            .catalog
            .models(&state.client, provider, key, false)
            .await
            .map_err(|message| {
                ProxyError::new(
                    StatusCode::BAD_GATEWAY,
                    format!("{}: {message}", provider.name),
                    "model_discovery_failed",
                )
            }),
    }
}

async fn request_model(
    headers: &HeaderMap,
    body: &[u8],
    default_model: &str,
) -> Result<(Value, String, Vec<u8>), ProxyError> {
    let invalid = || {
        ProxyError::new(
            StatusCode::BAD_REQUEST,
            "Send a JSON object or multipart form with a valid model ID",
            "invalid_request_error",
        )
    };
    let content_type = headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if content_type.starts_with("multipart/form-data") {
        let boundary = multer::parse_boundary(content_type).map_err(|_| invalid())?;
        let bytes = Bytes::copy_from_slice(body);
        let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(bytes) });
        let mut multipart = multer::Multipart::new(stream, boundary);
        let mut model = None;
        while let Some(field) = multipart.next_field().await.map_err(|_| invalid())? {
            if field.name() == Some("model") {
                if model.is_some() {
                    return Err(invalid());
                }
                let bytes = field.bytes().await.map_err(|_| invalid())?;
                model = Some(String::from_utf8(bytes.to_vec()).map_err(|_| invalid())?);
            }
        }
        let model = model
            .filter(|model| !model.trim().is_empty())
            .ok_or_else(invalid)?;
        return Ok((Value::Null, model, body.to_vec()));
    }
    let mut json: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let object = json.as_object_mut().ok_or_else(invalid)?;
    let model = match object.get("model") {
        None => default_model.to_owned(),
        Some(Value::String(model)) if !model.trim().is_empty() => model.clone(),
        _ => return Err(invalid()),
    };
    object.insert("model".into(), json!(model));
    let encoded = serde_json::to_vec(&json).map_err(internal)?;
    Ok((json, model, encoded))
}

fn route_model<'a>(
    providers: &'a [(Provider, ApplicationProvider)],
    requested: &str,
    multiple: bool,
) -> Result<(&'a Provider, &'a ApplicationProvider, String), ProxyError> {
    if multiple {
        let (prefix, model) = requested
            .split_once('/')
            .filter(|(_, model)| !model.is_empty())
            .ok_or_else(|| {
                ProxyError::new(
                    StatusCode::BAD_REQUEST,
                    "Multiple providers are enabled. Use a model ID such as prefix/model",
                    "model_prefix_required",
                )
            })?;
        let (provider, policy) = providers
            .iter()
            .find(|(provider, _)| provider.prefix == prefix)
            .ok_or_else(|| {
                ProxyError::new(
                    StatusCode::FORBIDDEN,
                    "This provider prefix is not enabled for this application",
                    "provider_not_allowed",
                )
            })?;
        Ok((provider, policy, model.to_owned()))
    } else {
        let (provider, policy) = providers.first().ok_or_else(|| {
            ProxyError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "No provider configured",
                "provider_unavailable",
            )
        })?;
        let model = requested
            .strip_prefix(&format!("{}/", provider.prefix))
            .unwrap_or(requested);
        if !requested.is_empty() && model.is_empty() {
            return Err(ProxyError::new(
                StatusCode::BAD_REQUEST,
                "Model ID cannot be empty",
                "invalid_request_error",
            ));
        }
        Ok((
            provider,
            policy,
            if requested.is_empty() {
                provider.default_model.clone()
            } else {
                model.to_owned()
            },
        ))
    }
}

// Rebuild inspected multipart fields, preserving their headers and binary contents.
// Never perform a global byte replacement: uploaded files may contain the model ID.
async fn rewrite_model(
    headers: &mut HeaderMap,
    body: &[u8],
    model: &str,
) -> Result<(Value, Vec<u8>), ProxyError> {
    let invalid = || {
        ProxyError::new(
            StatusCode::BAD_REQUEST,
            "Could not inspect the request model",
            "invalid_request_error",
        )
    };
    let content_type = headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !content_type.starts_with("multipart/form-data") {
        let mut json: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
        json.as_object_mut()
            .ok_or_else(invalid)?
            .insert("model".into(), json!(model));
        let encoded = serde_json::to_vec(&json).map_err(internal)?;
        return Ok((json, encoded));
    }
    let boundary = multer::parse_boundary(content_type).map_err(|_| invalid())?;
    let bytes = Bytes::copy_from_slice(body);
    let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(bytes) });
    let mut multipart = multer::Multipart::new(stream, boundary);
    let mut fields = Vec::new();
    let mut found = false;
    while let Some(field) = multipart.next_field().await.map_err(|_| invalid())? {
        let is_model = field.name() == Some("model");
        let field_headers = field.headers().clone();
        let bytes = field.bytes().await.map_err(|_| invalid())?;
        let bytes = if is_model {
            if found {
                return Err(invalid());
            }
            found = true;
            model.as_bytes().to_vec()
        } else {
            bytes.to_vec()
        };
        fields.push((field_headers, bytes));
    }
    if !found {
        return Err(invalid());
    }
    let boundary = loop {
        let candidate = format!("agenthub-{}", uuid::Uuid::new_v4());
        if fields.iter().all(|(_, bytes)| {
            !bytes
                .windows(candidate.len())
                .any(|window| window == candidate.as_bytes())
        }) {
            break candidate;
        }
    };
    let mut encoded = Vec::new();
    for (field_headers, bytes) in fields {
        encoded.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        for (name, value) in &field_headers {
            if name != "content-length" {
                encoded.extend_from_slice(name.as_str().as_bytes());
                encoded.extend_from_slice(b": ");
                encoded.extend_from_slice(value.as_bytes());
                encoded.extend_from_slice(b"\r\n");
            }
        }
        encoded.extend_from_slice(b"\r\n");
        encoded.extend_from_slice(&bytes);
        encoded.extend_from_slice(b"\r\n");
    }
    encoded.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    headers.insert(
        "content-type",
        format!("multipart/form-data; boundary={boundary}")
            .parse()
            .map_err(internal)?,
    );
    headers.remove("content-length");
    Ok((Value::Null, encoded))
}

async fn provider_key(
    db: &Database,
    credentials: &Arc<CredentialManager>,
    provider: &Provider,
) -> Result<String, ProxyError> {
    if matches!(provider.kind.as_str(), "ollama" | "compatible")
        && db.is_anonymous_provider(&provider.id).map_err(internal)?
    {
        return Ok(String::new());
    }
    let manager = credentials.clone();
    let id = provider.id.clone();
    let key = tokio::task::spawn_blocking(move || manager.get(&id))
        .await
        .map_err(|_| {
            ProxyError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "Credential storage is unavailable",
                "credential_storage_unavailable",
            )
        })?
        .map_err(|_| {
            let locked = credentials.status().state == "locked";
            ProxyError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                if locked {
                    "Credential storage is locked"
                } else {
                    "Credential storage is unavailable"
                },
                if locked {
                    "credential_storage_locked"
                } else {
                    "credential_storage_unavailable"
                },
            )
        })?
        .unwrap_or_default();
    if key.is_empty() && !matches!(provider.kind.as_str(), "ollama" | "compatible") {
        return Err(ProxyError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("{} has no API key", provider.name),
            "provider_unavailable",
        ));
    }
    Ok(key)
}

pub struct ProxyManager {
    db: Arc<Database>,
    credentials: Arc<CredentialManager>,
    config: Config,
    data_directory: std::path::PathBuf,
    servers: Mutex<HashMap<String, ServerHandle>>,
    terminal_log: bool,
    pub catalog: Arc<ModelCatalog>,
}

struct ServerHandle {
    token: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl ProxyManager {
    #[cfg(test)]
    pub fn new(db: Arc<Database>, config: Config, data_directory: &Path) -> Self {
        Self::with_terminal_log(
            db,
            config,
            data_directory,
            false,
            Arc::new(
                CredentialManager::new("agenthub".into(), "default".into(), data_directory)
                    .unwrap(),
            ),
        )
    }

    pub fn with_terminal_log(
        db: Arc<Database>,
        config: Config,
        data_directory: &Path,
        terminal_log: bool,
        credentials: Arc<CredentialManager>,
    ) -> Self {
        Self {
            db,
            credentials,
            config,
            data_directory: data_directory.to_path_buf(),
            servers: Mutex::new(HashMap::new()),
            terminal_log,
            catalog: Arc::new(ModelCatalog::default()),
        }
    }

    pub async fn start_all_best_effort(&self) -> anyhow::Result<()> {
        self.db
            .prune_requests(self.config.retention.request_metadata_days)?;
        for application in self
            .db
            .applications()?
            .into_iter()
            .filter(|app| app.enabled)
        {
            if let Err(error) = self.start(application.clone()).await {
                eprintln!(
                    "Could not start endpoint on port {}: {}",
                    application.port, error
                );
            }
        }
        Ok(())
    }

    pub async fn start_all(&self) -> anyhow::Result<Vec<Application>> {
        self.db
            .prune_requests(self.config.retention.request_metadata_days)?;
        let applications: Vec<_> = self
            .db
            .applications()?
            .into_iter()
            .filter(|app| app.enabled)
            .collect();
        for application in &applications {
            if let Err(error) = self.start(application.clone()).await {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(10), self.stop_all()).await;
                anyhow::bail!(
                    "Could not start endpoint on port {}: {}",
                    application.port,
                    error
                );
            }
        }
        Ok(applications)
    }

    pub async fn stop_all(&self) {
        let servers = std::mem::take(&mut *self.servers.lock().unwrap());
        for server in servers.values() {
            server.token.cancel();
        }
        for server in servers.into_values() {
            let _ = server.task.await;
        }
    }

    pub async fn start(&self, application: Application) -> anyhow::Result<()> {
        self.stop(&application.id).await;
        let listener =
            tokio::net::TcpListener::bind((self.config.server.bind.as_str(), application.port))
                .await?;
        let token = CancellationToken::new();
        let state = HandlerState {
            app_id: application.id.clone(),
            credentials: self.credentials.clone(),
            db: self.db.clone(),
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(
                    self.config.server.request_timeout_seconds,
                ))
                .build()?,
            conversations: ConversationLogger::new(&self.config.privacy, &self.data_directory),
            catalog: self.catalog.clone(),
            trace: None,
        };
        let router = Router::new().fallback(forward).with_state(state.clone());
        let router = if self.terminal_log {
            router.layer(middleware::from_fn_with_state(state, trace_request))
        } else {
            router
        };
        let shutdown = token.clone();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(shutdown.cancelled_owned())
                .await;
        });
        self.servers
            .lock()
            .unwrap()
            .insert(application.id, ServerHandle { token, task });
        Ok(())
    }

    pub async fn stop(&self, id: &str) {
        let server = self.servers.lock().unwrap().remove(id);
        if let Some(server) = server {
            server.token.cancel();
            let _ = server.task.await;
        }
    }

    pub async fn free_port(&self) -> anyhow::Result<u16> {
        let used = self
            .db
            .applications()?
            .into_iter()
            .map(|application| application.port)
            .collect::<Vec<_>>();
        for port in self.config.server.port_start..=self.config.server.port_end {
            if !used.contains(&port)
                && tokio::net::TcpListener::bind((self.config.server.bind.as_str(), port))
                    .await
                    .is_ok()
            {
                return Ok(port);
            }
        }
        anyhow::bail!("No free ports in the configured range")
    }
}

async fn trace_request(
    State(state): State<HandlerState>,
    mut request: Request,
    next: Next,
) -> Response {
    let app = state
        .db
        .application(&state.app_id)
        .ok()
        .flatten()
        .map(|app| app.name)
        .unwrap_or_else(|| "Unknown application".into());
    // Never print arbitrary paths or query strings supplied by a client.
    let path = if endpoint(request.uri().path()).is_some() {
        request.uri().path()
    } else {
        "<unsupported>"
    };
    let method = match *request.method() {
        Method::GET => "GET",
        Method::POST => "POST",
        _ => "OTHER",
    };
    let trace = RequestTrace::start(&app, method, path);
    request.extensions_mut().insert(trace.clone());
    let response = next.run(request).await;
    trace.status(response.status().as_u16());
    let (parts, body) = response.into_parts();
    let stream = async_stream::stream! {
        let mut body = body.into_data_stream();
        while let Some(item) = body.next().await {
            if item.is_err() {
                trace.error("response_stream_error");
                trace.finish();
                yield item;
                return;
            }
            yield item;
        }
        trace.finish();
    };
    Response::from_parts(parts, Body::from_stream(stream))
}

async fn forward(
    State(mut state): State<HandlerState>,
    trace: Option<Extension<Arc<RequestTrace>>>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    state.trace = trace.map(|Extension(trace)| trace);
    let path = uri
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or(uri.path());
    match forward_inner(&state, path, method, headers, &body).await {
        Ok(response) => response,
        Err(error) => {
            if let Some(trace) = &state.trace {
                trace.error(error.kind);
            }
            json_response(
                error.status,
                json!({"error":{"message":error.message,"type":error.kind}}),
            )
        }
    }
}

#[derive(Debug)]
struct ProxyError {
    status: StatusCode,
    message: String,
    kind: &'static str,
}

impl ProxyError {
    fn new(status: StatusCode, message: impl Into<String>, kind: &'static str) -> Self {
        Self {
            status,
            message: message.into(),
            kind,
        }
    }
}

async fn forward_inner(
    state: &HandlerState,
    path: &str,
    method: Method,
    mut headers: HeaderMap,
    body: &[u8],
) -> Result<Response, ProxyError> {
    let started = Instant::now();
    let endpoint = endpoint(path).ok_or_else(|| {
        ProxyError::new(
            StatusCode::NOT_FOUND,
            "Unsupported OpenAI-compatible endpoint",
            "unsupported_endpoint",
        )
    })?;
    let modality = modality(endpoint);
    let mut application = state
        .db
        .application(&state.app_id)
        .map_err(internal)?
        .ok_or_else(|| {
            ProxyError::new(
                StatusCode::UNAUTHORIZED,
                "Unknown application",
                "authentication_error",
            )
        })?;
    let supplied = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .or_else(|| {
            headers
                .get("x-api-key")
                .and_then(|value| value.to_str().ok())
        });
    if supplied != Some(application.api_key.as_str()) {
        record(
            state,
            &application,
            None,
            "",
            endpoint,
            modality,
            StatusCode::UNAUTHORIZED,
            started,
            body.len(),
            0,
            Some("authentication_error"),
            0,
            0,
        );
        return Err(ProxyError::new(
            StatusCode::UNAUTHORIZED,
            "Invalid agenthub API key",
            "authentication_error",
        ));
    }
    let mut routed_model = None;
    let mut routed_body = None;
    let selected_provider = if !application.providers.is_empty() {
        let multiple = application.providers.len() > 1;
        let mut providers = Vec::new();
        let mut missing = false;
        for policy in &application.providers {
            if let Some(provider) = state.db.provider(&policy.provider_id).map_err(internal)? {
                providers.push((provider, policy.clone()));
            } else {
                missing = true;
            }
        }
        if endpoint == "/models" && method == Method::GET {
            if missing {
                return Err(ProxyError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "A selected provider was deleted. Edit this connection to remove or replace it",
                    "provider_unavailable",
                ));
            }
            let catalogs = futures_util::future::join_all(providers.iter().map(|(provider, policy)| {
                let mut scoped = application.clone();
                scoped.model_access = policy.model_access;
                scoped.allowed_models = policy.allowed_models.clone();
                async move {
                    let key = provider_key(&state.db, &state.credentials, provider).await?;
                    let models = enabled_models(state, &scoped, provider, &key).await?;
                    Ok::<_, ProxyError>(models.into_iter().map(|model| json!({
                        "id": if multiple { format!("{}/{}", provider.prefix, model) } else { model },
                        "object": "model", "owned_by": provider.name
                    })).collect::<Vec<_>>())
                }
            })).await;
            let mut data = Vec::new();
            for catalog in catalogs {
                match catalog {
                    Ok(models) => data.extend(models),
                    Err(error) => {
                        record(
                            state,
                            &application,
                            None,
                            "",
                            endpoint,
                            modality,
                            error.status,
                            started,
                            body.len(),
                            0,
                            Some(error.kind),
                            0,
                            0,
                        );
                        return Err(error);
                    }
                }
            }
            let response_body =
                serde_json::to_vec(&json!({"object":"list","data":data})).map_err(internal)?;
            record(
                state,
                &application,
                None,
                "",
                endpoint,
                modality,
                StatusCode::OK,
                started,
                body.len(),
                response_body.len(),
                None,
                0,
                0,
            );
            return Ok(json_bytes(StatusCode::OK, response_body));
        }
        let (_, requested, _) = request_model(&headers, body, "").await?;
        let (provider, policy, model) = route_model(&providers, &requested, multiple).map_err(|error| {
            if missing && error.kind == "provider_not_allowed" {
                ProxyError::new(StatusCode::SERVICE_UNAVAILABLE, "A selected provider is unavailable. Edit this connection to remove or replace it", "provider_unavailable")
            } else { error }
        }).inspect_err(|error| {
            record(state, &application, None, &requested, endpoint, modality, error.status, started, body.len(), 0, Some(error.kind), 0, 0);
        })?;
        application.model_access = policy.model_access;
        application.allowed_models = policy.allowed_models.clone();
        routed_body = Some(rewrite_model(&mut headers, body, &model).await?);
        routed_model = Some(model);
        Some(provider.clone())
    } else {
        None
    };
    let provider = match selected_provider {
        Some(provider) => Some(provider),
        None => match application.provider_id.as_deref() {
            Some(id) => state.db.provider(id).map_err(internal)?,
            None => state.db.default_provider().map_err(internal)?,
        },
    }
    .ok_or_else(|| {
        record(
            state,
            &application,
            None,
            "",
            endpoint,
            modality,
            StatusCode::SERVICE_UNAVAILABLE,
            started,
            body.len(),
            0,
            Some("provider_unavailable"),
            0,
            0,
        );
        ProxyError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "No provider configured",
            "provider_unavailable",
        )
    })?;
    if let Some(trace) = &state.trace {
        trace.route(Some(&provider.name), "");
    }
    let key = match provider_key(&state.db, &state.credentials, &provider).await {
        Ok(key) => key,
        Err(error) => {
            record(
                state,
                &application,
                Some(&provider),
                &provider.default_model,
                endpoint,
                modality,
                error.status,
                started,
                body.len(),
                0,
                Some(error.kind),
                0,
                0,
            );
            return Err(error);
        }
    };
    if !supports(&provider.kind, endpoint) {
        record(
            state,
            &application,
            Some(&provider),
            &provider.default_model,
            endpoint,
            modality,
            StatusCode::NOT_IMPLEMENTED,
            started,
            body.len(),
            0,
            Some("unsupported_provider_capability"),
            0,
            0,
        );
        return Err(ProxyError::new(
            StatusCode::NOT_IMPLEMENTED,
            format!("{} does not support this endpoint", provider.name),
            "unsupported_provider_capability",
        ));
    }
    let models = enabled_models(state, &application, &provider, &key)
        .await
        .inspect_err(|_| {
            record(
                state,
                &application,
                Some(&provider),
                "",
                endpoint,
                modality,
                StatusCode::BAD_GATEWAY,
                started,
                body.len(),
                0,
                Some("model_discovery_failed"),
                0,
                0,
            );
        })?;
    if endpoint == "/models" && method == Method::GET {
        let response_body = serde_json::to_vec(&json!({
            "object":"list",
            "data":models.iter().map(|model| json!({"id":model,"object":"model","owned_by":provider.name})).collect::<Vec<_>>()
        }))
        .map_err(internal)?;
        record(
            state,
            &application,
            Some(&provider),
            &provider.default_model,
            endpoint,
            modality,
            StatusCode::OK,
            started,
            body.len(),
            response_body.len(),
            None,
            0,
            0,
        );
        return Ok(json_bytes(StatusCode::OK, response_body));
    }

    let (original_json, model, request_body) = if let Some((json, encoded)) = routed_body {
        (json, routed_model.unwrap(), encoded)
    } else {
        let (_, requested, _) = request_model(&headers, body, &provider.default_model).await?;
        let model = requested
            .strip_prefix(&format!("{}/", provider.prefix))
            .unwrap_or(&requested)
            .to_owned();
        let (json, encoded) = rewrite_model(&mut headers, body, &model).await?;
        (json, model, encoded)
    };
    if !models.contains(&model) {
        record(
            state,
            &application,
            Some(&provider),
            &model,
            endpoint,
            modality,
            StatusCode::FORBIDDEN,
            started,
            body.len(),
            0,
            Some("model_not_allowed"),
            0,
            0,
        );
        return Err(ProxyError::new(
            StatusCode::FORBIDDEN,
            "This model is not enabled for this application",
            "model_not_allowed",
        ));
    }
    if let Some(trace) = &state.trace {
        trace.route(Some(&provider.name), &model);
    }
    let wants_stream = original_json.get("stream").and_then(Value::as_bool) == Some(true);
    let adapted = adapt_request(&provider, path, &model, &key, &original_json, &request_body)?;
    if wants_stream && adapted.translated {
        return Err(ProxyError::new(
            StatusCode::NOT_IMPLEMENTED,
            "Streaming translation is not supported for this provider",
            "unsupported_provider_capability",
        ));
    }
    let mut request = state.client.request(method, adapted.url);
    for (name, value) in &headers {
        if !matches!(
            name.as_str(),
            "host" | "authorization" | "x-api-key" | "content-length" | "accept-encoding"
        ) {
            request = request.header(name, value);
        }
    }
    request = authenticate_provider(request, &provider.kind, &key);
    let upstream = request.body(adapted.body).send().await.map_err(|_| {
        record(
            state,
            &application,
            Some(&provider),
            &model,
            endpoint,
            modality,
            StatusCode::BAD_GATEWAY,
            started,
            body.len(),
            0,
            Some("upstream_connection_error"),
            0,
            0,
        );
        ProxyError::new(
            StatusCode::BAD_GATEWAY,
            "The provider request failed",
            "upstream_connection_error",
        )
    })?;
    let status = upstream.status();
    let response_headers = upstream.headers().clone();
    let is_stream = response_headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    if is_stream && !adapted.translated {
        return streaming_response(
            state,
            upstream,
            response_headers,
            application,
            provider,
            model,
            endpoint.to_string(),
            modality.to_string(),
            started,
            body.to_vec(),
        );
    }
    let bytes = upstream.bytes().await.map_err(|_| {
        ProxyError::new(
            StatusCode::BAD_GATEWAY,
            "The provider response could not be read",
            "upstream_response_error",
        )
    })?;
    let response_body = adapt_response(&provider, path, status.as_u16(), &bytes);
    let (tokens_in, tokens_out) = usage(&response_body);
    if let Some(trace) = &state.trace {
        if let Some(counts) = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|value| token_counts(&value))
        {
            trace.usage(counts);
        }
        if status.as_u16() >= 400 {
            trace.error("upstream_error");
        }
    }
    let error_type = (status.as_u16() >= 400).then_some("upstream_error");
    record(
        state,
        &application,
        Some(&provider),
        &model,
        endpoint,
        modality,
        status,
        started,
        body.len(),
        response_body.len(),
        error_type,
        tokens_in,
        tokens_out,
    );
    let _ = state.conversations.log(
        &application.id,
        &provider.id,
        endpoint,
        body,
        &response_body,
    );
    response_with_headers(status, &response_headers, Body::from(response_body))
}

fn authenticate_provider(
    request: reqwest::RequestBuilder,
    kind: &str,
    key: &str,
) -> reqwest::RequestBuilder {
    match kind {
        "azure" => request.header("api-key", key),
        "anthropic" => request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"),
        "google" => request,
        _ if !key.is_empty() => request.bearer_auth(key),
        _ => request,
    }
}

type CheckResult = std::result::Result<(), (Option<u16>, &'static str)>;

fn check_http_error(status: u16) -> &'static str {
    match status {
        400 | 422 => "The provider rejected the test request. Check the model and endpoint; this model may not support the test parameters.",
        401 | 403 => "Authentication or permission denied. Check the API key and access to the default model.",
        404 => "The endpoint or default model was not found. Check the base URL and model or deployment ID.",
        429 => "The provider reported a rate or quota limit. Check usage and billing, then retry.",
        500..=599 => "The provider reported a server error. Try again later or check the provider's service status.",
        _ => "The provider rejected the test request. Check the provider configuration and service status.",
    }
}

/// Test the configured model directly, without recording client traffic or conversation bodies.
pub(crate) async fn check_provider(
    client: &reqwest::Client,
    provider: &Provider,
    key: &str,
) -> CheckResult {
    if key.is_empty() && !matches!(provider.kind.as_str(), "ollama" | "compatible") {
        return Err((
            None,
            "No API key is available. Configure the key or unlock your system keyring.",
        ));
    }
    // Reasoning can consume output tokens before the model produces visible text.
    // Use the newer limit for OpenAI and Azure; deployment names are not reliable
    // indicators of model family. Other adapters expect the max_tokens field.
    let body = if matches!(provider.kind.as_str(), "openai" | "azure") {
        json!({"model": provider.default_model, "messages": [{"role": "user", "content": "Hi"}], "max_completion_tokens": 1024, "stream": false})
    } else {
        json!({"model": provider.default_model, "messages": [{"role": "user", "content": "Hi"}], "max_tokens": 1024, "stream": false})
    };
    let raw =
        serde_json::to_vec(&body).map_err(|_| (None, "Could not prepare the test request."))?;
    let adapted = adapt_request(
        provider,
        "/v1/chat/completions",
        &provider.default_model,
        key,
        &body,
        &raw,
    )
    .map_err(|_| {
        (
            None,
            "Could not prepare the test request. Check the provider configuration.",
        )
    })?;
    let request = client
        .post(adapted.url)
        .header("content-type", "application/json")
        .body(adapted.body);
    let response = authenticate_provider(request, &provider.kind, key).send().await.map_err(|error| {
        if error.is_timeout() { (None, "The test timed out. Check connectivity or whether the model is still loading.") }
        else { (None, "Could not connect to the provider. Check the base URL, network, and provider service.") }
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err((Some(status.as_u16()), check_http_error(status.as_u16())));
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| (None, "The provider response could not be read."))?;
        if bytes.len().saturating_add(chunk.len()) > 1_048_576 {
            return Err((None, "The provider response was too large to verify."));
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| (None, "The provider returned an invalid chat response."))?;
    if check_response_has_text(&provider.kind, &value) {
        Ok(())
    } else {
        Err((None, "The provider returned no verifiable text; the test may need more output tokens or the response format may be unsupported."))
    }
}

fn check_response_has_text(kind: &str, value: &Value) -> bool {
    let has_text = |value: &Value| value.as_str().is_some_and(|text| !text.trim().is_empty());
    match kind {
        "anthropic" => value
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.get("text").is_some_and(has_text))
            }),
        "google" => value
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.get("text").is_some_and(has_text))
            }),
        _ => value
            .pointer("/choices/0/message/content")
            .is_some_and(has_text),
    }
}

struct AdaptedRequest {
    url: String,
    body: Vec<u8>,
    translated: bool,
}

fn adapt_request(
    provider: &Provider,
    path: &str,
    model: &str,
    key: &str,
    json_body: &Value,
    raw: &[u8],
) -> Result<AdaptedRequest, ProxyError> {
    let suffix = path.strip_prefix("/v1").unwrap_or(path);
    match provider.kind.as_str() {
        "anthropic" if suffix.starts_with("/chat/completions") => {
            let messages = json_body
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let system = messages
                .iter()
                .filter(|message| message.get("role").and_then(Value::as_str) == Some("system"))
                .filter_map(|message| message.get("content").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            let messages = messages
                .into_iter()
                .filter(|message| message.get("role").and_then(Value::as_str) != Some("system"))
                .collect::<Vec<_>>();
            let body = json!({
                "model":model,
                "messages":messages,
                "system":system,
                "max_tokens":json_body.get("max_tokens").and_then(Value::as_u64).unwrap_or(4096),
                "temperature":json_body.get("temperature").cloned().unwrap_or(json!(1))
            });
            Ok(AdaptedRequest {
                url: format!("{}/messages", provider.base_url.trim_end_matches('/')),
                body: serde_json::to_vec(&body).map_err(internal)?,
                translated: true,
            })
        }
        "google" if suffix.starts_with("/chat/completions") => {
            let contents = json_body
                .get("messages")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|message| message.get("role").and_then(Value::as_str) != Some("system"))
                .map(|message| {
                    json!({
                        "role":if message.get("role").and_then(Value::as_str)==Some("assistant") {"model"} else {"user"},
                        "parts":[{"text":message.get("content").and_then(Value::as_str).unwrap_or("")}]
                    })
                })
                .collect::<Vec<_>>();
            let body = json!({
                "contents":contents,
                "generationConfig":{
                    "temperature":json_body.get("temperature").cloned().unwrap_or(json!(1)),
                    "maxOutputTokens":json_body.get("max_tokens").cloned().unwrap_or(json!(4096))
                }
            });
            Ok(AdaptedRequest {
                url: format!(
                    "{}/models/{}:generateContent?key={}",
                    provider.base_url.trim_end_matches('/'),
                    model,
                    key
                ),
                body: serde_json::to_vec(&body).map_err(internal)?,
                translated: true,
            })
        }
        "azure" => Ok(AdaptedRequest {
            url: format!(
                "{}/openai/deployments/{}{}{}",
                provider.base_url.trim_end_matches('/'),
                model,
                suffix,
                if suffix.contains('?') {
                    "&api-version=2024-10-21"
                } else {
                    "?api-version=2024-10-21"
                }
            ),
            body: passthrough_body(path, json_body, raw),
            translated: false,
        }),
        _ => Ok(AdaptedRequest {
            url: format!("{}{}", provider.base_url.trim_end_matches('/'), suffix),
            body: passthrough_body(path, json_body, raw),
            translated: false,
        }),
    }
}

fn passthrough_body(path: &str, json_body: &Value, raw: &[u8]) -> Vec<u8> {
    let path = path.split('?').next().unwrap_or(path);
    let endpoint = path.strip_prefix("/v1").unwrap_or(path);
    if endpoint != "/chat/completions"
        || json_body.get("stream").and_then(Value::as_bool) != Some(true)
    {
        return raw.to_vec();
    }

    let Some(mut body) = json_body.as_object().cloned() else {
        return raw.to_vec();
    };
    if let Some(Value::Object(options)) = body.get_mut("stream_options") {
        options.insert("include_usage".into(), json!(true));
    } else {
        body.insert("stream_options".into(), json!({"include_usage": true}));
    }
    serde_json::to_vec(&Value::Object(body)).unwrap_or_else(|_| raw.to_vec())
}

fn adapt_response(provider: &Provider, path: &str, status: u16, raw: &[u8]) -> Vec<u8> {
    if status >= 400 || !path.contains("chat/completions") {
        return raw.to_vec();
    }
    let value: Value = match serde_json::from_slice(raw) {
        Ok(value) => value,
        Err(_) => return raw.to_vec(),
    };
    let converted = match provider.kind.as_str() {
        "anthropic" => {
            let text = value
                .get("content")
                .and_then(Value::as_array)
                .and_then(|content| content.first())
                .and_then(|content| content.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let usage = value.get("usage").cloned().unwrap_or(Value::Null);
            Some(json!({
                "id":value.get("id").cloned().unwrap_or(json!("agenthub")),
                "object":"chat.completion",
                "model":value.get("model").cloned().unwrap_or(json!(provider.default_model)),
                "choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":"stop"}],
                "usage":{
                    "prompt_tokens":usage.get("input_tokens").cloned().unwrap_or(json!(0)),
                    "completion_tokens":usage.get("output_tokens").cloned().unwrap_or(json!(0)),
                    "total_tokens":usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0)
                        + usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0)
                }
            }))
        }
        "google" => {
            let text = value
                .pointer("/candidates/0/content/parts/0/text")
                .and_then(Value::as_str)
                .unwrap_or("");
            let usage = value.get("usageMetadata").cloned().unwrap_or(Value::Null);
            Some(json!({
                "id":"agenthub",
                "object":"chat.completion",
                "model":provider.default_model,
                "choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":"stop"}],
                "usage":{
                    "prompt_tokens":usage.get("promptTokenCount").cloned().unwrap_or(json!(0)),
                    "completion_tokens":usage.get("candidatesTokenCount").cloned().unwrap_or(json!(0)),
                    "total_tokens":usage.get("totalTokenCount").cloned().unwrap_or(json!(0))
                }
            }))
        }
        _ => None,
    };
    converted
        .and_then(|value| serde_json::to_vec(&value).ok())
        .unwrap_or_else(|| raw.to_vec())
}

#[allow(clippy::too_many_arguments)]
fn streaming_response(
    state: &HandlerState,
    upstream: reqwest::Response,
    response_headers: HeaderMap,
    application: Application,
    provider: Provider,
    model: String,
    endpoint: String,
    modality: String,
    started: Instant,
    request_body: Vec<u8>,
) -> Result<Response, ProxyError> {
    let status = upstream.status();
    let db = state.db.clone();
    let conversations = state.conversations.clone();
    let trace = state.trace.clone();
    let capture_response = conversations.enabled();
    let public_model = if model.is_empty() {
        String::new()
    } else {
        format!("{}/{}", provider.prefix, model)
    };
    let stream = async_stream::stream! {
        let mut upstream_stream = upstream.bytes_stream();
        let mut response_bytes = 0_u64;
        let mut captured = Vec::new();
        let mut stream_usage = StreamingUsage::default();
        while let Some(item) = upstream_stream.next().await {
            let chunk = match item {
                Ok(chunk) => chunk,
                Err(error) => {
                    let (tokens_in, tokens_out) = stream_usage.finish();
                    if let Some(trace) = &trace {
                        trace.usage((stream_usage.tokens_in, stream_usage.tokens_out));
                        trace.error("upstream_response_error");
                    }
                    let _ = db.record(&RequestRecord {
                        application_id: &application.id,
                        provider_id: Some(&provider.id),
                        model: &model,
                        public_model: &public_model,
                        endpoint: &endpoint,
                        modality: &modality,
                        status: StatusCode::BAD_GATEWAY.as_u16(),
                        tokens_in,
                        tokens_out,
                        duration_ms: started.elapsed().as_millis() as u64,
                        request_bytes: request_body.len() as u64,
                        response_bytes,
                        error_type: Some("upstream_response_error"),
                    });
                    yield Err::<Bytes, std::io::Error>(std::io::Error::other(error));
                    return;
                }
            };
            response_bytes += chunk.len() as u64;
            stream_usage.feed(&chunk);
            if let Some(trace) = &trace { trace.usage((stream_usage.tokens_in, stream_usage.tokens_out)); }
            if capture_response {
                captured.extend_from_slice(&chunk);
            }
            yield Ok::<Bytes, std::io::Error>(chunk);
        }
        let (tokens_in, tokens_out) = stream_usage.finish();
        if let Some(trace) = &trace {
            trace.usage((stream_usage.tokens_in, stream_usage.tokens_out));
            if status.as_u16() >= 400 { trace.error("upstream_error"); }
        }
        let _ = db.record(&RequestRecord {
            application_id: &application.id,
            provider_id: Some(&provider.id),
            model: &model,
            public_model: &public_model,
            endpoint: &endpoint,
            modality: &modality,
            status: status.as_u16(),
            tokens_in,
            tokens_out,
            duration_ms: started.elapsed().as_millis() as u64,
            request_bytes: request_body.len() as u64,
            response_bytes,
            error_type: (status.as_u16() >= 400).then_some("upstream_error"),
        });
        if capture_response {
            let _ = conversations.log(
                &application.id,
                &provider.id,
                &endpoint,
                &request_body,
                &captured,
            );
        }
    };
    response_with_headers(status, &response_headers, Body::from_stream(stream))
}

#[allow(clippy::too_many_arguments)]
fn record(
    state: &HandlerState,
    application: &Application,
    provider: Option<&Provider>,
    model: &str,
    endpoint: &str,
    modality: &str,
    status: StatusCode,
    started: Instant,
    request_bytes: usize,
    response_bytes: usize,
    error_type: Option<&str>,
    tokens_in: u64,
    tokens_out: u64,
) {
    let public_model = provider
        .filter(|_| !model.is_empty())
        .map(|provider| format!("{}/{}", provider.prefix, model))
        .unwrap_or_else(|| model.to_owned());
    let _ = state.db.record(&RequestRecord {
        application_id: &application.id,
        provider_id: provider.map(|value| value.id.as_str()),
        model,
        public_model: &public_model,
        endpoint,
        modality,
        status: status.as_u16(),
        tokens_in,
        tokens_out,
        duration_ms: started.elapsed().as_millis() as u64,
        request_bytes: request_bytes as u64,
        response_bytes: response_bytes as u64,
        error_type,
    });
}

fn endpoint(path: &str) -> Option<&'static str> {
    let path = path.split('?').next().unwrap_or(path);
    [
        "/models",
        "/chat/completions",
        "/completions",
        "/responses",
        "/embeddings",
        "/images/generations",
        "/images/edits",
        "/images/variations",
        "/audio/speech",
        "/audio/transcriptions",
        "/audio/translations",
    ]
    .into_iter()
    .find(|candidate| path == *candidate || path.strip_prefix("/v1") == Some(*candidate))
}

fn modality(endpoint: &str) -> &'static str {
    if endpoint.starts_with("/audio") {
        "audio"
    } else if endpoint.starts_with("/images") {
        "image"
    } else if endpoint == "/embeddings" {
        "embedding"
    } else if endpoint == "/models" {
        "model"
    } else {
        "text"
    }
}

fn supports(kind: &str, endpoint: &str) -> bool {
    match kind {
        "anthropic" => matches!(endpoint, "/models" | "/chat/completions"),
        "google" => matches!(endpoint, "/models" | "/chat/completions"),
        _ => true,
    }
}

fn usage(body: &[u8]) -> (u64, u64) {
    let mut counts = (None, None);
    if let Ok(parsed) = serde_json::from_slice::<Value>(body) {
        update_usage(&mut counts, token_counts(&parsed));
    } else {
        if body.starts_with(b"data:") || body.starts_with(b"event:") || body.starts_with(b":") {
            let mut stream = StreamingUsage::default();
            stream.feed(body);
            let streamed = stream.finish();
            if streamed != (0, 0) {
                return streamed;
            }
        }
        for line in body.split(|byte| *byte == b'\n') {
            if let Ok(parsed) = serde_json::from_slice::<Value>(line) {
                update_usage(&mut counts, token_counts(&parsed));
            }
        }
    }
    (counts.0.unwrap_or(0), counts.1.unwrap_or(0))
}

#[derive(Default)]
struct StreamingUsage {
    buffer: Vec<u8>,
    tokens_in: Option<u64>,
    tokens_out: Option<u64>,
}

impl StreamingUsage {
    fn feed(&mut self, chunk: &[u8]) {
        self.buffer.extend_from_slice(chunk);
        while let Some(end) = sse_event_end(&self.buffer) {
            let event = self.buffer.drain(..end).collect::<Vec<_>>();
            self.update(&event);
        }
    }

    fn finish(&mut self) -> (u64, u64) {
        if !self.buffer.is_empty() {
            let event = std::mem::take(&mut self.buffer);
            self.update(&event);
        }
        (self.tokens_in.unwrap_or(0), self.tokens_out.unwrap_or(0))
    }

    fn update(&mut self, event: &[u8]) {
        let mut data = Vec::new();
        for line in event.split(|byte| *byte == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(value) = line.strip_prefix(b"data:") {
                if !data.is_empty() {
                    data.push(b'\n');
                }
                data.extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            }
        }
        if let Ok(value) = serde_json::from_slice::<Value>(&data) {
            let mut counts = (self.tokens_in, self.tokens_out);
            update_usage(&mut counts, token_counts(&value));
            (self.tokens_in, self.tokens_out) = counts;
        }
    }
}

fn sse_event_end(buffer: &[u8]) -> Option<usize> {
    let lf_end = buffer
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|position| position + 2);
    let crlf_end = buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4);
    lf_end.into_iter().chain(crlf_end).min()
}

fn token_counts(value: &Value) -> Option<(Option<u64>, Option<u64>)> {
    let usage_objects = [
        value.get("usage"),
        value.get("usageMetadata"),
        value.pointer("/response/usage"),
        value.pointer("/data/usage"),
    ];
    for usage in usage_objects.into_iter().flatten() {
        let input = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .or_else(|| usage.get("promptTokenCount"))
            .and_then(Value::as_u64);
        let output = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .or_else(|| usage.get("candidatesTokenCount"))
            .and_then(Value::as_u64);
        if input.is_some() || output.is_some() {
            return Some((input, output));
        }
    }

    let input = value.get("prompt_eval_count").and_then(Value::as_u64);
    let output = value.get("eval_count").and_then(Value::as_u64);
    (input.is_some() || output.is_some()).then_some((input, output))
}

fn update_usage(
    current: &mut (Option<u64>, Option<u64>),
    next: Option<(Option<u64>, Option<u64>)>,
) {
    if let Some((tokens_in, tokens_out)) = next {
        if tokens_in.is_some() {
            current.0 = tokens_in;
        }
        if tokens_out.is_some() {
            current.1 = tokens_out;
        }
    }
}

fn internal(_error: impl std::fmt::Display) -> ProxyError {
    ProxyError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Agenthub encountered an internal error",
        "internal_error",
    )
}

fn response_with_headers(
    status: StatusCode,
    headers: &HeaderMap,
    body: Body,
) -> Result<Response, ProxyError> {
    let mut response = Response::builder().status(status);
    for (name, value) in headers {
        if !matches!(
            name.as_str(),
            "content-length" | "content-encoding" | "transfer-encoding" | "connection"
        ) {
            response = response.header(name, value);
        }
    }
    response.body(body).map_err(internal)
}

fn json_bytes(status: StatusCode, body: Vec<u8>) -> Response {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .expect("valid static response")
}

fn json_response(status: StatusCode, value: Value) -> Response {
    json_bytes(status, value.to_string().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parses_and_validates_request_models() {
        let headers = HeaderMap::new();
        let (_, model, encoded) = request_model(&headers, br#"{"messages":[]}"#, "default")
            .await
            .unwrap();
        assert_eq!(model, "default");
        assert_eq!(
            serde_json::from_slice::<Value>(&encoded).unwrap()["model"],
            "default"
        );
        for body in [
            b"invalid".as_slice(),
            b"[]",
            br#"{"model":null}"#,
            br#"{"model":1}"#,
            br#"{"model":""}"#,
            br#"{"model":" "}"#,
        ] {
            assert_eq!(
                request_model(&headers, body, "default")
                    .await
                    .unwrap_err()
                    .status,
                StatusCode::BAD_REQUEST
            );
        }
        let (_, model, encoded) =
            request_model(&headers, br#"{"model":"first","model":"last"}"#, "default")
                .await
                .unwrap();
        assert_eq!(model, "last");
        assert_eq!(
            serde_json::from_slice::<Value>(&encoded).unwrap()["model"],
            "last"
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            "content-type",
            "multipart/form-data; boundary=test".parse().unwrap(),
        );
        let body = b"--test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n\r\nbinary\r\n--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nspeech\r\n--test--\r\n";
        let (json, model, encoded) = request_model(&headers, body, "default").await.unwrap();
        assert_eq!(json, Value::Null);
        assert_eq!(model, "speech");
        assert_eq!(encoded, body);
        for body in [
            b"--test--\r\n".as_slice(),
            b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n\r\n--test--\r\n",
            b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\na\r\n--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nb\r\n--test--\r\n",
            b"malformed",
            b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n\xff\r\n--test--\r\n",
        ] {
            assert!(request_model(&headers, body, "default").await.is_err());
        }
        headers.insert("content-type", "multipart/form-data".parse().unwrap());
        assert!(request_model(&headers, body, "default").await.is_err());
    }

    #[tokio::test]
    async fn discovers_provider_models_with_authentication_pagination_and_errors() {
        let router = Router::new().fallback(axum::routing::get(
            |OriginalUri(uri): OriginalUri, headers: HeaderMap| async move {
                let path = uri.path();
                let query = uri.query().unwrap_or("");
                let response = if path.starts_with("/status/") {
                    return (StatusCode::UNAUTHORIZED, "denied".to_string());
                } else if path.starts_with("/invalid/") {
                    return (StatusCode::OK, "not json".to_string());
                } else if path.starts_with("/empty/") {
                    json!({"data":[]})
                } else if path.starts_with("/missing-cursor/") {
                    json!({"data":[{"id":"one"}],"has_more":true})
                } else if path.starts_with("/infinite/") {
                    json!({"models":[{"name":"models/one"}],"nextPageToken":"again"})
                } else if path.starts_with("/google/") {
                    assert!(query.contains("key=secret"));
                    assert!(headers.get("authorization").is_none());
                    if query.contains("pageToken=next") {
                        json!({"models":[{"name":"models/two"}]})
                    } else {
                        json!({"models":[{"name":"models/one"}],"nextPageToken":"next"})
                    }
                } else if path.starts_with("/anthropic/") {
                    assert_eq!(headers["x-api-key"], "secret");
                    assert_eq!(headers["anthropic-version"], "2023-06-01");
                    if query.contains("after_id=one") {
                        json!({"data":[{"id":"two"}],"has_more":false})
                    } else {
                        json!({"data":[{"id":"one"}],"has_more":true,"last_id":"one"})
                    }
                } else if path.starts_with("/azure/") {
                    assert_eq!(headers["api-key"], "secret");
                    assert_eq!(path, "/azure/openai/models");
                    assert_eq!(query, "api-version=2024-10-21");
                    json!({"data":[{"id":"one"},{"id":"two"}]})
                } else {
                    if path.starts_with("/openai/") {
                        assert_eq!(headers["authorization"], "Bearer secret");
                    } else {
                        assert!(headers.get("authorization").is_none());
                    }
                    json!({"data":[{"id":"two"},{"id":"one"},{"id":"one"},{},{"id":""},{"id":12}]})
                };
                (StatusCode::OK, response.to_string())
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::new();
        for kind in ["openai", "anthropic", "google", "azure", "compatible"] {
            let models = discover_models(
                &client,
                kind,
                &format!("http://{address}/{kind}/"),
                if kind == "compatible" { "" } else { "secret" },
            )
            .await
            .unwrap();
            assert_eq!(models, vec!["one", "two"]);
        }
        for (path, kind, message) in [
            ("status", "compatible", "status 401"),
            ("invalid", "compatible", "invalid model list"),
            ("empty", "compatible", "no models"),
            ("missing-cursor", "anthropic", "invalid model page"),
            ("infinite", "google", "too many model pages"),
        ] {
            let error = discover_models(&client, kind, &format!("http://{address}/{path}"), "")
                .await
                .unwrap_err();
            assert!(error.contains(message), "{error}");
            assert!(!error.contains("secret"));
        }
        assert!(discover_models(&client, "compatible", "not a URL", "")
            .await
            .unwrap_err()
            .contains("Could not connect"));
        task.abort();
        let _ = task.await;
    }

    #[tokio::test]
    async fn enforces_model_access_on_every_endpoint() {
        let upstream = Router::new()
            .route(
                "/v1/models",
                axum::routing::get(|| async {
                    axum::Json(json!({"data":[{"id":"model"},{"id":"other"}]}))
                }),
            )
            .route(
                "/v1/chat/completions",
                axum::routing::post(|axum::Json(body): axum::Json<Value>| async {
                    axum::Json(body)
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&directory.path().join("test.db")).unwrap());
        let mut provider = provider("compatible");
        provider.base_url = format!("http://{address}/v1");
        db.save_provider(&provider).unwrap();
        let mut application = Application {
            id: "test".into(),
            name: "Test".into(),
            port: 43100,
            api_key: "secret".into(),
            provider_id: None,
            enabled: true,
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
            providers: vec![],
        };
        db.save_application(&application).unwrap();
        let state = HandlerState {
            app_id: application.id.clone(),
            db: db.clone(),
            credentials: {
                let manager = Arc::new(
                    CredentialManager::new("agenthub".into(), "default".into(), directory.path())
                        .unwrap(),
                );
                manager.create_vault("test password".into(), false).unwrap();
                manager
            },
            client: reqwest::Client::new(),
            conversations: ConversationLogger::new(&Config::default().privacy, directory.path()),
            catalog: Arc::new(ModelCatalog::default()),
            trace: None,
        };
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer secret".parse().unwrap());
        headers.insert("content-type", "application/json".parse().unwrap());
        let list = |response: Response| async {
            serde_json::from_slice::<Value>(
                &axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap()
        };
        let response = forward_inner(&state, "/v1/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap();
        assert_eq!(list(response).await["data"][0]["id"], "model");
        for endpoint in [
            "/chat/completions",
            "/completions",
            "/responses",
            "/embeddings",
            "/images/generations",
            "/images/edits",
            "/images/variations",
            "/audio/speech",
            "/audio/transcriptions",
            "/audio/translations",
        ] {
            let error = forward_inner(
                &state,
                endpoint,
                Method::POST,
                headers.clone(),
                br#"{"model":"other","stream":true}"#,
            )
            .await
            .unwrap_err();
            assert_eq!(error.status, StatusCode::FORBIDDEN);
            assert_eq!(error.kind, "model_not_allowed");
        }
        let response = forward_inner(
            &state,
            "/v1/chat/completions",
            Method::POST,
            headers.clone(),
            b"{}",
        )
        .await
        .unwrap();
        assert_eq!(list(response).await["model"], "model");
        application.model_access = ModelAccess::Selected;
        application.allowed_models = vec!["other".into()];
        db.save_application(&application).unwrap();
        let response = forward_inner(&state, "/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap();
        assert_eq!(
            list(response).await["data"],
            json!([{"id":"other","object":"model","owned_by":provider.name}])
        );
        assert_eq!(
            forward_inner(
                &state,
                "/chat/completions",
                Method::POST,
                headers.clone(),
                b"{}"
            )
            .await
            .unwrap_err()
            .status,
            StatusCode::FORBIDDEN
        );
        let response = forward_inner(
            &state,
            "/v1/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"other"}"#,
        )
        .await
        .unwrap();
        assert_eq!(list(response).await["model"], "other");
        let mut multipart_headers = headers.clone();
        multipart_headers.insert(
            "content-type",
            "multipart/form-data; boundary=test".parse().unwrap(),
        );
        let denied = forward_inner(
            &state,
            "/v1/audio/transcriptions",
            Method::POST,
            multipart_headers,
            b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nmodel\r\n--test--\r\n",
        )
        .await
        .unwrap_err();
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        application.allowed_models.clear();
        db.save_application(&application).unwrap();
        let response = forward_inner(&state, "/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap();
        assert_eq!(list(response).await["data"], json!([]));
        assert!(forward_inner(
            &state,
            "/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"other"}"#
        )
        .await
        .is_err());
        application.model_access = ModelAccess::All;
        db.save_application(&application).unwrap();
        let response = forward_inner(&state, "/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap();
        assert_eq!(list(response).await["data"].as_array().unwrap().len(), 2);
        assert_eq!(
            forward_inner(
                &state,
                "/chat/completions",
                Method::POST,
                headers.clone(),
                br#"{"model":"unknown"}"#
            )
            .await
            .unwrap_err()
            .status,
            StatusCode::FORBIDDEN
        );
        let response = forward_inner(
            &state,
            "/v1/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"other"}"#,
        )
        .await
        .unwrap();
        assert_eq!(list(response).await["model"], "other");
        task.abort();
        let _ = task.await;
        state.catalog.invalidate(&provider.id);
        assert_eq!(
            forward_inner(&state, "/models", Method::GET, headers, b"")
                .await
                .unwrap_err()
                .kind,
            "model_discovery_failed"
        );
    }

    fn provider(kind: &str) -> Provider {
        Provider {
            id: "provider".into(),
            name: "Provider".into(),
            kind: kind.into(),
            base_url: "https://example.test/v1".into(),
            default_model: "model".into(),
            prefix: "p".into(),
            is_default: true,
            has_secret: true,
        }
    }

    #[test]
    fn provider_check_requires_nonempty_text() {
        for (kind, response) in [
            ("openai", json!({"choices":[{"message":{"content":"Hi"}}]})),
            ("anthropic", json!({"content":[{"text":"Hi"}]})),
            (
                "google",
                json!({"candidates":[{"content":{"parts":[{"text":"Hi"}]}}]}),
            ),
        ] {
            assert!(check_response_has_text(kind, &response));
            assert!(!check_response_has_text(kind, &json!({})));
        }
        assert!(!check_response_has_text(
            "openai",
            &json!({"choices":[{"message":{"content":" "}}]})
        ));
        assert!(!check_response_has_text(
            "anthropic",
            &json!({"content":[]})
        ));
        assert!(!check_response_has_text(
            "google",
            &json!({"candidates":[{}]})
        ));
    }

    #[tokio::test]
    async fn provider_checks_use_chat_adapters_and_safe_errors() {
        let router = Router::new().fallback(axum::routing::post(
            |OriginalUri(uri): OriginalUri, headers: HeaderMap, body: Bytes| async move {
                let path = uri.path();
                let value: Value = serde_json::from_slice(&body).unwrap();
                if path.starts_with("/anthropic/") {
                    assert_eq!(headers["x-api-key"], "secret");
                    assert_eq!(value["max_tokens"], 1024);
                    return (
                        StatusCode::OK,
                        json!({"content":[{"text":"Hi"}]}).to_string(),
                    );
                }
                if path.starts_with("/google/") {
                    assert!(uri.query().unwrap().contains("key=secret"));
                    assert_eq!(value["generationConfig"]["maxOutputTokens"], 1024);
                    return (
                        StatusCode::OK,
                        json!({"candidates":[{"content":{"parts":[{"text":"Hi"}]}}]}).to_string(),
                    );
                }
                if path.starts_with("/azure/") {
                    assert_eq!(headers["api-key"], "secret");
                    assert!(path.contains("/openai/deployments/my-deployment/chat/completions"));
                    assert_eq!(uri.query(), Some("api-version=2024-10-21"));
                    assert_eq!(value["model"], "my-deployment");
                    assert_eq!(value["max_completion_tokens"], 1024);
                    assert!(value.get("max_tokens").is_none());
                } else if [
                    "/compatible/",
                    "/ollama/",
                    "/aws/",
                    "/openrouter/",
                    "/deepseek/",
                ]
                .iter()
                .any(|prefix| path.starts_with(prefix))
                {
                    assert_eq!(value["max_tokens"], 1024);
                    assert!(value.get("max_completion_tokens").is_none());
                    if path.starts_with("/deepseek/") {
                        assert_eq!(headers["authorization"], "Bearer secret");
                    }
                } else {
                    assert_eq!(headers["authorization"], "Bearer secret");
                    assert_eq!(value["max_completion_tokens"], 1024);
                    assert!(value.get("max_tokens").is_none());
                }
                assert_eq!(value["messages"][0]["content"], "Hi");
                if path.starts_with("/denied/") {
                    return (StatusCode::UNAUTHORIZED, "secret raw error".into());
                }
                if path.starts_with("/invalid/") {
                    return (StatusCode::OK, "invalid".into());
                }
                if path.starts_with("/unexpected/") {
                    return (StatusCode::OK, "{}".into());
                }
                if path.starts_with("/large/") {
                    return (StatusCode::OK, "x".repeat(1_048_577));
                }
                if path.starts_with("/slow/") {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                (
                    StatusCode::OK,
                    json!({"choices":[{"message":{"role":"assistant","content":"Hi"}}]})
                        .to_string(),
                )
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::new();
        for kind in [
            "openai",
            "anthropic",
            "google",
            "azure",
            "compatible",
            "ollama",
            "aws",
            "openrouter",
            "deepseek",
        ] {
            let mut p = provider(kind);
            p.base_url = format!("http://{address}/{kind}");
            if kind == "azure" {
                p.default_model = "my-deployment".into();
            }
            assert_eq!(
                check_provider(
                    &client,
                    &p,
                    if kind == "compatible" || kind == "ollama" {
                        ""
                    } else {
                        "secret"
                    }
                )
                .await,
                Ok(())
            );
        }
        let mut p = provider("openai");
        assert!(check_provider(&client, &p, "")
            .await
            .unwrap_err()
            .1
            .contains("API key"));
        for (path, expected) in [
            ("denied", "Authentication"),
            ("invalid", "invalid"),
            ("unexpected", "no verifiable text"),
            ("large", "too large"),
        ] {
            p.base_url = format!("http://{address}/{path}");
            let error = check_provider(&client, &p, "secret").await.unwrap_err();
            assert!(error.1.contains(expected));
            assert!(!error.1.contains("secret"));
            assert_eq!(error.0, if path == "denied" { Some(401) } else { None });
        }
        p.base_url = format!("http://{address}/slow");
        let short = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(10))
            .build()
            .unwrap();
        assert!(check_provider(&short, &p, "secret")
            .await
            .unwrap_err()
            .1
            .contains("timed out"));
        task.abort();
        assert!(check_provider(&short, &p, "secret")
            .await
            .unwrap_err()
            .1
            .contains("connect"));
        for code in [400, 422, 401, 403, 404, 429, 500, 503, 301] {
            assert!(!check_http_error(code).is_empty());
        }
    }

    #[tokio::test]
    async fn routes_models_without_confusing_upstream_namespaces() {
        let mut first = provider("compatible");
        first.prefix = "az".into();
        let mut second = first.clone();
        second.id = "other".into();
        second.prefix = "or".into();
        let binding = |provider: &Provider| ApplicationProvider {
            provider_id: provider.id.clone(),
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
        };
        let providers = vec![
            (first.clone(), binding(&first)),
            (second.clone(), binding(&second)),
        ];
        assert_eq!(
            route_model(&providers, "az/shared", true).unwrap().0.id,
            first.id
        );
        assert_eq!(
            route_model(&providers, "or/openai/shared", true).unwrap().2,
            "openai/shared"
        );
        for model in ["", "shared", "az/"] {
            assert_eq!(
                route_model(&providers, model, true).unwrap_err().kind,
                "model_prefix_required"
            );
        }
        assert_eq!(
            route_model(&providers, "unknown/shared", true)
                .unwrap_err()
                .kind,
            "provider_not_allowed"
        );
        assert_eq!(
            route_model(&providers[..1], "az/shared", false).unwrap().2,
            "shared"
        );
        assert_eq!(
            route_model(&providers[..1], "shared", false).unwrap().2,
            "shared"
        );
        assert_eq!(
            route_model(&providers[..1], "openai/shared", false)
                .unwrap()
                .2,
            "openai/shared"
        );
        assert_eq!(route_model(&providers[..1], "", false).unwrap().2, "model");
        assert_eq!(
            route_model(&providers[..1], "az/", false).unwrap_err().kind,
            "invalid_request_error"
        );
        assert_eq!(
            route_model(&[], "shared", false).unwrap_err().kind,
            "provider_unavailable"
        );
        let directory = tempfile::tempdir().unwrap();
        let credentials = Arc::new(
            CredentialManager::new("agenthub".into(), "default".into(), directory.path()).unwrap(),
        );
        credentials
            .create_vault("test password".into(), false)
            .unwrap();
        let db = Database::open(&directory.path().join("test.db")).unwrap();
        assert!(provider_key(&db, &credentials, &first)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(
            provider_key(&db, &credentials, &provider("openai"))
                .await
                .unwrap_err()
                .kind,
            "provider_unavailable"
        );
        db.save_provider(&first).unwrap();
        credentials.lock().unwrap();
        assert_eq!(
            provider_key(&db, &credentials, &first)
                .await
                .unwrap_err()
                .kind,
            "credential_storage_locked"
        );
        db.set_anonymous_provider(&first.id, true).unwrap();
        assert!(provider_key(&db, &credentials, &first)
            .await
            .unwrap()
            .is_empty());
        db.set_anonymous_provider(&first.id, false).unwrap();
        assert_eq!(
            provider_key(&db, &credentials, &first)
                .await
                .unwrap_err()
                .kind,
            "credential_storage_locked"
        );
    }

    #[tokio::test]
    async fn rewrites_only_multipart_model_and_preserves_files_and_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "content-type",
            "multipart/form-data; boundary=test".parse().unwrap(),
        );
        headers.insert("content-length", "123".parse().unwrap());
        let mut body = b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\nContent-Length: 9\r\n\r\naz/shared\r\n--test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.bin\"\r\nContent-Type: application/octet-stream\r\nX-Custom: yes\r\n\r\n".to_vec();
        body.extend_from_slice(b"\x00\xffaz/shared\r\n--test--\r\n");
        let (_, encoded) = rewrite_model(&mut headers, &body, "shared").await.unwrap();
        assert!(headers.get("content-length").is_none());
        let (_, model, _) = request_model(&headers, &encoded, "").await.unwrap();
        assert_eq!(model, "shared");
        let boundary = multer::parse_boundary(headers["content-type"].to_str().unwrap()).unwrap();
        let stream =
            futures_util::stream::once(
                async move { Ok::<_, std::io::Error>(Bytes::from(encoded)) },
            );
        let mut multipart = multer::Multipart::new(stream, boundary);
        multipart
            .next_field()
            .await
            .unwrap()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let file = multipart.next_field().await.unwrap().unwrap();
        assert_eq!(file.file_name(), Some("test.bin"));
        assert_eq!(file.headers()["x-custom"], "yes");
        assert_eq!(file.bytes().await.unwrap().as_ref(), b"\x00\xffaz/shared");
        for invalid in [
            b"--test\r\nContent-Disposition: form-data; name=\"other\"\r\n\r\nx\r\n--test--\r\n".as_slice(),
            b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\na\r\n--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nb\r\n--test--\r\n".as_slice(),
            b"malformed".as_slice(),
        ] {
            headers.insert("content-type", "multipart/form-data; boundary=test".parse().unwrap());
            assert!(rewrite_model(&mut headers, invalid, "shared").await.is_err());
        }
        headers.insert("content-type", "multipart/form-data".parse().unwrap());
        assert!(rewrite_model(&mut headers, &body, "shared").await.is_err());
        headers.insert("content-type", "application/json".parse().unwrap());
        for invalid in [b"[]".as_slice(), b"invalid".as_slice()] {
            assert!(rewrite_model(&mut headers, invalid, "shared")
                .await
                .is_err());
        }
        let (json, _) = rewrite_model(
            &mut headers,
            br#"{"model":"az/shared","other":"az/shared"}"#,
            "shared",
        )
        .await
        .unwrap();
        assert_eq!(json["model"], "shared");
        assert_eq!(json["other"], "az/shared");
    }

    #[tokio::test]
    async fn multiple_providers_aggregate_route_enforce_and_record_independently() {
        use axum::response::IntoResponse;
        let router = Router::new().fallback(|OriginalUri(uri): OriginalUri, method: Method, headers: HeaderMap, body: Bytes| async move {
            assert!(headers.get("authorization").is_none());
            if method == Method::GET {
                axum::Json(json!({"data":[{"id":"shared"},{"id":"other"}]})).into_response()
            } else {
                if headers.get("content-type").is_some_and(|header| header.to_str().unwrap().starts_with("multipart/form-data")) {
                    let (_, model, _) = request_model(&headers, &body, "").await.unwrap();
                    assert_eq!(model, "shared");
                    return axum::Json(json!({"model":model,"upstream":uri.path()})).into_response();
                }
                let mut json: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(json["model"], "shared");
                if json["stream"] == true {
                    return ([("content-type", "text/event-stream")], "data: {\"model\":\"shared\",\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":3}}\n\ndata: [DONE]\n\n").into_response();
                }
                json["upstream"] = json!(uri.path());
                axum::Json(json).into_response()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&directory.path().join("multi.db")).unwrap());
        let mut first = provider("compatible");
        first.id = "first".into();
        first.prefix = "az".into();
        first.default_model = "shared".into();
        first.base_url = format!("http://{address}/azure/v1");
        let mut second = first.clone();
        second.id = "second".into();
        second.prefix = "ant".into();
        second.base_url = format!("http://{address}/anthropic/v1");
        db.save_provider(&first).unwrap();
        db.save_provider(&second).unwrap();
        let mut app = Application {
            id: "app".into(),
            name: "Client".into(),
            port: 43100,
            api_key: "secret".into(),
            provider_id: None,
            enabled: true,
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
            providers: vec![
                ApplicationProvider {
                    provider_id: first.id.clone(),
                    model_access: ModelAccess::Selected,
                    allowed_models: vec!["shared".into()],
                },
                ApplicationProvider {
                    provider_id: second.id.clone(),
                    model_access: ModelAccess::All,
                    allowed_models: vec![],
                },
            ],
        };
        db.save_application(&app).unwrap();
        let state = HandlerState {
            app_id: app.id.clone(),
            db: db.clone(),
            credentials: {
                let manager = Arc::new(
                    CredentialManager::new("agenthub".into(), "default".into(), directory.path())
                        .unwrap(),
                );
                manager.create_vault("test password".into(), false).unwrap();
                manager
            },
            client: reqwest::Client::new(),
            conversations: ConversationLogger::new(&Config::default().privacy, directory.path()),
            catalog: Arc::new(ModelCatalog::default()),
            trace: None,
        };
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer secret".parse().unwrap());
        let list = forward_inner(&state, "/v1/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap();
        let list: Value = serde_json::from_slice(
            &axum::body::to_bytes(list.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            list["data"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["az/shared", "ant/other", "ant/shared"]
        );
        for (prefix, path) in [
            ("az", "/azure/v1/chat/completions"),
            ("ant", "/anthropic/v1/chat/completions"),
        ] {
            let response = forward_inner(
                &state,
                "/v1/chat/completions",
                Method::POST,
                headers.clone(),
                json!({"model":format!("{prefix}/shared")})
                    .to_string()
                    .as_bytes(),
            )
            .await
            .unwrap();
            let response: Value = serde_json::from_slice(
                &axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(response["upstream"], path);
        }
        let stats = db.stats().unwrap();
        assert_eq!(stats.recent[0].model, "shared");
        assert_eq!(stats.recent[0].public_model, "ant/shared");
        assert_eq!(stats.recent[1].public_model, "az/shared");
        second.prefix = "new".into();
        db.save_provider(&second).unwrap();
        assert_eq!(db.stats().unwrap().recent[0].public_model, "ant/shared");
        assert_eq!(
            forward_inner(
                &state,
                "/chat/completions",
                Method::POST,
                headers.clone(),
                br#"{"model":"ant/shared"}"#
            )
            .await
            .unwrap_err()
            .kind,
            "provider_not_allowed"
        );
        second.prefix = "ant".into();
        db.save_provider(&second).unwrap();
        let stream = forward_inner(
            &state,
            "/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"az/shared","stream":true}"#,
        )
        .await
        .unwrap();
        assert_eq!(stream.headers()["content-type"], "text/event-stream");
        let bytes = axum::body::to_bytes(stream.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(std::str::from_utf8(&bytes).unwrap().contains("[DONE]"));
        let stats = db.stats().unwrap();
        assert_eq!(stats.recent[0].public_model, "az/shared");
        assert_eq!(stats.recent[0].tokens_in, 2);
        assert_eq!(stats.recent[0].tokens_out, 3);
        let mut multipart_headers = headers.clone();
        multipart_headers.insert(
            "content-type",
            "multipart/form-data; boundary=test".parse().unwrap(),
        );
        let multipart = b"--test\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nant/shared\r\n--test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"binary.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n\x00\xffant/shared\r\n--test--\r\n";
        let response = forward_inner(
            &state,
            "/audio/transcriptions",
            Method::POST,
            multipart_headers,
            multipart,
        )
        .await
        .unwrap();
        let response: Value = serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(response["model"], "shared");
        assert_eq!(response["upstream"], "/anthropic/v1/audio/transcriptions");
        for (body, kind) in [
            (r#"{}"#, "model_prefix_required"),
            (r#"{"model":"shared"}"#, "model_prefix_required"),
            (r#"{"model":"none/shared"}"#, "provider_not_allowed"),
            (r#"{"model":"az/other","stream":true}"#, "model_not_allowed"),
        ] {
            assert_eq!(
                forward_inner(
                    &state,
                    "/v1/chat/completions",
                    Method::POST,
                    headers.clone(),
                    body.as_bytes()
                )
                .await
                .unwrap_err()
                .kind,
                kind
            );
        }
        second.base_url = "http://127.0.0.1:1".into();
        db.save_provider(&second).unwrap();
        state.catalog.invalidate(&second.id);
        let error = forward_inner(&state, "/models", Method::GET, headers.clone(), b"")
            .await
            .unwrap_err();
        assert_eq!(error.kind, "model_discovery_failed");
        assert!(error.message.contains(&second.name));
        assert!(forward_inner(
            &state,
            "/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"az/shared"}"#
        )
        .await
        .is_ok());
        db.delete_provider(&second.id).unwrap();
        assert_eq!(
            forward_inner(&state, "/models", Method::GET, headers.clone(), b"")
                .await
                .unwrap_err()
                .kind,
            "provider_unavailable"
        );
        assert!(forward_inner(
            &state,
            "/chat/completions",
            Method::POST,
            headers.clone(),
            br#"{"model":"az/shared"}"#
        )
        .await
        .is_ok());
        assert_eq!(
            forward_inner(
                &state,
                "/chat/completions",
                Method::POST,
                headers.clone(),
                br#"{"model":"ant/shared"}"#
            )
            .await
            .unwrap_err()
            .kind,
            "provider_unavailable"
        );
        app.providers.truncate(1);
        db.save_application(&app).unwrap();
        for body in [
            br#"{"model":"shared"}"#.as_slice(),
            br#"{"model":"az/shared"}"#.as_slice(),
            b"{}".as_slice(),
        ] {
            assert!(forward_inner(
                &state,
                "/chat/completions",
                Method::POST,
                headers.clone(),
                body
            )
            .await
            .is_ok());
        }
        let response = forward_inner(&state, "/models", Method::GET, headers, b"")
            .await
            .unwrap();
        let list: Value = serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(list["data"][0]["id"], "shared");
        task.abort();
        let _ = task.await;
    }

    #[test]
    fn recognizes_supported_routes_and_modalities() {
        assert_eq!(
            endpoint("/v1/chat/completions?beta=true"),
            Some("/chat/completions")
        );
        assert_eq!(endpoint("/unknown"), None);
        assert_eq!(modality("/audio/speech"), "audio");
        assert_eq!(modality("/images/generations"), "image");
        assert_eq!(modality("/embeddings"), "embedding");
        assert!(!supports("anthropic", "/images/generations"));
    }

    #[test]
    fn builds_passthrough_and_azure_urls() {
        let request = adapt_request(
            &provider("openai"),
            "/v1/responses",
            "model",
            "key",
            &json!({}),
            b"{}",
        )
        .unwrap();
        assert_eq!(request.url, "https://example.test/v1/responses");
        let request = adapt_request(
            &provider("azure"),
            "/v1/chat/completions",
            "deployment",
            "key",
            &json!({}),
            b"{}",
        )
        .unwrap();
        assert!(request
            .url
            .contains("deployments/deployment/chat/completions"));
        assert!(request.url.contains("api-version="));
    }

    #[test]
    fn requests_usage_for_streaming_chat_completions() {
        let request = adapt_request(
            &provider("openai"),
            "/v1/chat/completions?trace=true",
            "model",
            "key",
            &json!({
                "model":"model",
                "stream":true,
                "stream_options":{"custom":true}
            }),
            br#"{"model":"model","stream":true,"stream_options":{"custom":true}}"#,
        )
        .unwrap();
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["stream_options"]["custom"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);

        let non_streaming = adapt_request(
            &provider("openai"),
            "/v1/chat/completions",
            "model",
            "key",
            &json!({"stream":false}),
            b"{\"stream\":false}",
        )
        .unwrap();
        assert_eq!(non_streaming.body, b"{\"stream\":false}");
    }

    #[test]
    fn translates_anthropic_and_google_chat() {
        let anthropic = provider("anthropic");
        let request = adapt_request(
            &anthropic,
            "/v1/chat/completions",
            "model",
            "key",
            &json!({"messages":[{"role":"system","content":"safe"},{"role":"user","content":"hi"}]}),
            b"",
        )
        .unwrap();
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["system"], "safe");
        assert_eq!(body["messages"][0]["content"], "hi");
        let response = adapt_response(
            &anthropic,
            "/v1/chat/completions",
            200,
            br#"{"content":[{"text":"ok"}],"usage":{"input_tokens":1,"output_tokens":2}}"#,
        );
        assert_eq!(usage(&response), (1, 2));

        let google = provider("google");
        let request = adapt_request(
            &google,
            "/v1/chat/completions",
            "model",
            "key",
            &json!({"messages":[{"role":"assistant","content":"hello"}]}),
            b"",
        )
        .unwrap();
        assert!(request.url.contains("generateContent?key=key"));
        assert_eq!(
            serde_json::from_slice::<Value>(&request.body).unwrap()["contents"][0]["role"],
            "model"
        );
    }

    #[test]
    fn reads_streaming_and_provider_specific_usage() {
        let mut stream = StreamingUsage::default();
        stream.feed(b"data: {\"choices\":[]}\n\n");
        stream.feed(b"data: {\"usage\":{\"prompt_tokens\":12");
        stream.feed(b",\"completion_tokens\":7}}\n\n");
        stream.feed(b"data: [DONE]\n\n");
        assert_eq!(stream.finish(), (12, 7));

        let mut response_stream = StreamingUsage::default();
        response_stream.feed(
            b"data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":4,\"output_tokens\":9}}}\r\n\r\n",
        );
        assert_eq!(response_stream.finish(), (4, 9));
        assert_eq!(
            usage(b"data: {\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":3}}\n\n"),
            (2, 3)
        );

        assert_eq!(usage(b"{\"prompt_eval_count\":3,\"eval_count\":5}"), (3, 5));
        assert_eq!(
            usage(b"{\"response\":{\"usage\":{\"input_tokens\":6,\"output_tokens\":8}}}"),
            (6, 8)
        );
        assert_eq!(usage(b"not json"), (0, 0));
    }

    #[tokio::test]
    async fn starts_an_ipv6_loopback_listener_when_available() {
        let Ok(probe) = tokio::net::TcpListener::bind(("::1", 0)).await else {
            return;
        };
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let directory = tempfile::tempdir().unwrap();
        let database = Arc::new(Database::open(&directory.path().join("gateway.db")).unwrap());
        let application = Application {
            id: "ipv6".into(),
            name: "IPv6".into(),
            port,
            api_key: "secret".into(),
            provider_id: None,
            enabled: true,
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
            providers: vec![],
        };
        database.save_application(&application).unwrap();
        let mut config = Config::default();
        config.server.bind = "::1".into();
        let manager = ProxyManager::new(database, config, directory.path());
        manager.start(application).await.unwrap();
        assert!(tokio::net::TcpStream::connect(("::1", port)).await.is_ok());
        manager.stop_all().await;
    }

    #[tokio::test]
    async fn starts_authenticates_and_restarts_application_listener() {
        let directory = tempfile::tempdir().unwrap();
        let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let database = Arc::new(Database::open(&directory.path().join("gateway.db")).unwrap());
        let application = Application {
            id: "application".into(),
            name: "Test".into(),
            port,
            api_key: "secret".into(),
            provider_id: None,
            enabled: true,
            model_access: ModelAccess::DefaultOnly,
            allowed_models: vec![],
            providers: vec![],
        };
        database.save_application(&application).unwrap();
        let mut config = Config::default();
        config.server.port_start = port;
        config.server.port_end = port;
        let manager = ProxyManager::new(database, config, directory.path());
        assert_eq!(
            manager.free_port().await.unwrap_err().to_string(),
            "No free ports in the configured range"
        );

        manager.start(application.clone()).await.unwrap();
        let url = format!("http://127.0.0.1:{port}/v1/models");
        let unauthorized = reqwest::Client::new().get(&url).send().await.unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
        let unavailable = reqwest::Client::new()
            .get(&url)
            .bearer_auth("secret")
            .send()
            .await
            .unwrap();
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

        manager.start(application).await.unwrap();
        let restarted = reqwest::Client::new()
            .get(url)
            .bearer_auth("secret")
            .send()
            .await
            .unwrap();
        assert_eq!(restarted.status(), StatusCode::SERVICE_UNAVAILABLE);
        manager.stop("application").await;
        manager.stop("missing").await;
    }
}
