//! Successful catalogs only; failures never broaden model access.
use crate::{model::Provider, proxy::discover_models};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(300);
type CatalogEntry = (Instant, String, String, Vec<String>);

#[derive(Default)]
pub struct ModelCatalog {
    entries: Mutex<HashMap<String, CatalogEntry>>,
    generations: Mutex<HashMap<String, u64>>,
}

impl ModelCatalog {
    pub fn invalidate(&self, id: &str) {
        let mut generations = self.generations.lock().unwrap();
        *generations.entry(id.to_owned()).or_default() += 1;
        self.entries.lock().unwrap().remove(id);
    }

    fn cached(&self, provider: &Provider) -> Option<Vec<String>> {
        self.entries
            .lock()
            .unwrap()
            .get(&provider.id)
            .filter(|(created, kind, url, _)| {
                created.elapsed() < TTL && kind == &provider.kind && url == &provider.base_url
            })
            .map(|(_, _, _, models)| models.clone())
    }

    pub async fn models(
        &self,
        client: &reqwest::Client,
        provider: &Provider,
        key: &str,
        refresh: bool,
    ) -> Result<Vec<String>, String> {
        if !refresh {
            if let Some(models) = self.cached(provider) {
                return Ok(models);
            }
        }
        // A forced refresh failure must not leave an older successful catalog usable.
        self.invalidate(&provider.id);
        let generation = self.generations.lock().unwrap()[&provider.id];
        let models = discover_models(client, &provider.kind, &provider.base_url, key).await?;
        let generations = self.generations.lock().unwrap();
        if generations.get(&provider.id) == Some(&generation) {
            self.entries.lock().unwrap().insert(
                provider.id.clone(),
                (
                    Instant::now(),
                    provider.kind.clone(),
                    provider.base_url.clone(),
                    models.clone(),
                ),
            );
        }
        Ok(models)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_checks_identity_expiry_and_invalidation() {
        let catalog = ModelCatalog::default();
        let mut provider = Provider {
            id: "p".into(),
            name: "Local".into(),
            kind: "ollama".into(),
            base_url: "http://localhost".into(),
            default_model: "m".into(),
            prefix: "local".into(),
            is_default: false,
            has_secret: false,
        };
        assert_eq!(catalog.cached(&provider), None);
        let entry = (
            Instant::now(),
            provider.kind.clone(),
            provider.base_url.clone(),
            vec!["m".into()],
        );
        catalog.entries.lock().unwrap().insert("p".into(), entry);
        assert_eq!(catalog.cached(&provider), Some(vec!["m".into()]));
        provider.base_url.push_str("/v1");
        assert_eq!(catalog.cached(&provider), None);
        provider.base_url = "http://localhost".into();
        provider.kind = "compatible".into();
        assert_eq!(catalog.cached(&provider), None);
        provider.kind = "ollama".into();
        catalog.entries.lock().unwrap().get_mut("p").unwrap().0 = Instant::now() - TTL;
        assert_eq!(catalog.cached(&provider), None);
        catalog.invalidate("p");
        assert!(catalog.entries.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn caches_success_refreshes_and_discards_failures() {
        use axum::{routing::get, Router};
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let fails = Arc::new(AtomicBool::new(false));
        let counter = calls.clone();
        let fail = fails.clone();
        let router = Router::new().route(
            "/models",
            get(move || {
                let counter = counter.clone();
                let fail = fail.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    if fail.load(Ordering::SeqCst) {
                        (
                            axum::http::StatusCode::BAD_GATEWAY,
                            "unavailable".to_owned(),
                        )
                    } else {
                        (
                            axum::http::StatusCode::OK,
                            r#"{"data":[{"id":"one"}]}"#.to_owned(),
                        )
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider = Provider {
            id: "p".into(),
            name: "Local".into(),
            kind: "compatible".into(),
            base_url: format!("http://{address}"),
            default_model: "one".into(),
            prefix: "local".into(),
            is_default: false,
            has_secret: false,
        };
        let catalog = ModelCatalog::default();
        let client = reqwest::Client::new();
        assert_eq!(
            catalog.models(&client, &provider, "", false).await.unwrap(),
            vec!["one"]
        );
        catalog.models(&client, &provider, "", false).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        catalog.models(&client, &provider, "", true).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        fails.store(true, Ordering::SeqCst);
        assert!(catalog.models(&client, &provider, "", true).await.is_err());
        assert!(catalog.cached(&provider).is_none());
        assert!(catalog.models(&client, &provider, "", false).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        task.abort();
        let _ = task.await;
    }

    #[tokio::test]
    async fn invalidated_inflight_catalog_cannot_repopulate_cache() {
        use std::sync::Arc;
        let started = Arc::new(tokio::sync::Notify::new());
        let proceed = Arc::new(tokio::sync::Notify::new());
        let notify = started.clone();
        let release = proceed.clone();
        let router = axum::Router::new().route(
            "/models",
            axum::routing::get(move || {
                let notify = notify.clone();
                let release = release.clone();
                async move {
                    notify.notify_one();
                    release.notified().await;
                    axum::Json(serde_json::json!({"data":[{"id":"old"}]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider = Provider {
            id: "p".into(),
            name: "Local".into(),
            kind: "compatible".into(),
            base_url: format!("http://{address}"),
            default_model: "old".into(),
            prefix: "local".into(),
            is_default: false,
            has_secret: false,
        };
        let catalog = Arc::new(ModelCatalog::default());
        let cache = catalog.clone();
        let request_provider = provider.clone();
        let request = tokio::spawn(async move {
            cache
                .models(&reqwest::Client::new(), &request_provider, "", false)
                .await
        });
        started.notified().await;
        catalog.invalidate("p");
        proceed.notify_one();
        assert_eq!(request.await.unwrap().unwrap(), vec!["old"]);
        assert!(catalog.cached(&provider).is_none());
        server.abort();
        let _ = server.await;
    }
}
