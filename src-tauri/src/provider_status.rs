use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider_id: String,
    pub state: &'static str,
    pub checked_at: Option<String>,
    pub http_status: Option<u16>,
    pub detail: Option<&'static str>,
}

#[derive(Default)]
pub struct ProviderStatuses {
    inner: Mutex<Statuses>,
}

#[derive(Default)]
struct Statuses {
    next_generation: u64,
    entries: HashMap<String, (u64, ProviderStatus)>,
}

impl ProviderStatuses {
    pub fn list(&self) -> Vec<ProviderStatus> {
        self.inner
            .lock()
            .unwrap()
            .entries
            .values()
            .map(|(_, status)| status.clone())
            .collect()
    }

    pub fn begin(&self, id: &str) -> Option<u64> {
        let mut inner = self.inner.lock().unwrap();
        if inner
            .entries
            .get(id)
            .is_some_and(|(_, status)| status.state == "checking")
        {
            return None;
        }
        let checked_at = inner
            .entries
            .get(id)
            .and_then(|(_, status)| status.checked_at.clone());
        inner.next_generation += 1;
        let generation = inner.next_generation;
        inner.entries.insert(
            id.to_string(),
            (
                generation,
                ProviderStatus {
                    provider_id: id.to_string(),
                    state: "checking",
                    checked_at,
                    http_status: None,
                    detail: None,
                },
            ),
        );
        Some(generation)
    }

    pub fn finish(
        &self,
        id: &str,
        generation: u64,
        result: std::result::Result<(), (Option<u16>, &'static str)>,
    ) -> Option<ProviderStatus> {
        let mut inner = self.inner.lock().unwrap();
        let (current, status) = inner.entries.get_mut(id)?;
        if *current != generation {
            return None;
        }
        let (state, http_status, detail) = match result {
            Ok(()) => ("passed", None, None),
            Err((http_status, detail)) => ("failed", http_status, Some(detail)),
        };
        *status = ProviderStatus {
            provider_id: id.to_string(),
            state,
            checked_at: Some(chrono::Utc::now().to_rfc3339()),
            http_status,
            detail,
        };
        Some(status.clone())
    }

    pub fn invalidate(&self, id: &str) {
        self.inner.lock().unwrap().entries.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_are_single_flight_and_invalidated_results_cannot_return() {
        let statuses = ProviderStatuses::default();
        assert!(statuses.list().is_empty());
        let first = statuses.begin("p").unwrap();
        assert!(statuses.begin("p").is_none());
        assert_eq!(statuses.list()[0].state, "checking");
        statuses.invalidate("p");
        let second = statuses.begin("p").unwrap();
        assert!(statuses.finish("p", first, Ok(())).is_none());
        let failed = statuses
            .finish("p", second, Err((Some(401), "Check credentials")))
            .unwrap();
        assert_eq!(failed.state, "failed");
        assert_eq!(failed.http_status, Some(401));
        assert!(failed.checked_at.is_some());
        let third = statuses.begin("p").unwrap();
        assert_eq!(statuses.finish("p", third, Ok(())).unwrap().state, "passed");
        statuses.invalidate("p");
        assert!(statuses.finish("p", third, Ok(())).is_none());
    }
}
