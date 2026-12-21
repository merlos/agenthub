use serde::{Deserialize, Serialize};

pub fn default_prefix(kind: &str, name: &str) -> String {
    match kind {
        "openai" => "oai".into(),
        "anthropic" => "ant".into(),
        "google" => "gem".into(),
        "azure" => "az".into(),
        "aws" => "aws".into(),
        "openrouter" => "or".into(),
        "deepseek" => "ds".into(),
        "ollama" => "ollama".into(),
        _ => {
            let mut slug = name
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            slug.truncate(64);
            if slug.is_empty() {
                "custom".into()
            } else {
                slug
            }
        }
    }
}

pub fn validate_prefix(prefix: &str) -> Result<(), String> {
    if prefix.is_empty()
        || prefix.len() > 64
        || !prefix
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        || !prefix.as_bytes()[0].is_ascii_alphanumeric()
    {
        return Err("Prefix must be 1–64 lowercase letters, digits or hyphens, starting with a letter or digit".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub default_model: String,
    pub prefix: String,
    pub is_default: bool,
    pub has_secret: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub default_model: String,
    pub prefix: String,
    pub is_default: bool,
    pub api_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub id: String,
    pub name: String,
    pub port: u16,
    pub api_key: String,
    pub provider_id: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub model_access: ModelAccess,
    #[serde(default)]
    pub allowed_models: Vec<String>,
    #[serde(default)]
    pub providers: Vec<ApplicationProvider>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationProvider {
    pub provider_id: String,
    #[serde(default)]
    pub model_access: ModelAccess,
    #[serde(default)]
    pub allowed_models: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelAccess {
    #[default]
    DefaultOnly,
    Selected,
    All,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationInput {
    pub id: Option<String>,
    pub name: String,
    pub provider_id: Option<String>,
    pub enabled: Option<bool>,
    pub model_access: Option<ModelAccess>,
    pub allowed_models: Option<Vec<String>>,
    pub providers: Option<Vec<ApplicationProvider>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestStat {
    pub id: i64,
    pub application: String,
    pub provider: String,
    pub model: String,
    pub public_model: String,
    pub endpoint: String,
    pub modality: String,
    pub status: u16,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub accumulated_tokens_in: u64,
    pub accumulated_tokens_out: u64,
    pub duration_ms: u64,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub error_type: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStat {
    pub day: String,
    pub requests: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTokenStat {
    pub provider: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub average_tokens_per_second: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenSummary {
    pub requests: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub total_tokens: u64,
    pub average_tokens: f64,
    pub average_tokens_per_second: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenBucket {
    pub date: String,
    #[serde(flatten)]
    pub usage: TokenSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsage {
    pub provider_id: String,
    pub total_tokens: u64,
    pub month_tokens: u64,
    pub period_start: String,
    pub period_end: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStats {
    pub provider_id: String,
    pub provider_name: String,
    pub billing_start_day: u32,
    pub period_start: String,
    pub period_end: String,
    pub current: TokenSummary,
    pub historical: TokenSummary,
    pub daily: Vec<TokenBucket>,
    pub monthly: Vec<TokenBucket>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationProviderStats {
    pub provider_id: Option<String>,
    pub provider_name: String,
    #[serde(flatten)]
    pub usage: TokenSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationStats {
    pub application_id: String,
    pub application_name: String,
    pub historical: TokenSummary,
    pub providers: Vec<ApplicationProviderStats>,
    pub daily: Vec<TokenBucket>,
    pub monthly: Vec<TokenBucket>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub requests: u64,
    pub success_rate: f64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub average_duration_ms: f64,
    pub p95_duration_ms: f64,
    pub provider_tokens: Vec<ProviderTokenStat>,
    pub daily: Vec<DailyStat>,
    pub recent: Vec<RequestStat>,
}

#[derive(Clone, Debug)]
pub struct RequestRecord<'a> {
    pub application_id: &'a str,
    pub provider_id: Option<&'a str>,
    pub model: &'a str,
    pub public_model: &'a str,
    pub endpoint: &'a str,
    pub modality: &'a str,
    pub status: u16,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub duration_ms: u64,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub error_type: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_prefix_validation() {
        for (kind, expected) in [
            ("openai", "oai"),
            ("anthropic", "ant"),
            ("google", "gem"),
            ("azure", "az"),
            ("aws", "aws"),
            ("openrouter", "or"),
            ("deepseek", "ds"),
            ("ollama", "ollama"),
            ("compatible", "my-local-endpoint"),
        ] {
            assert_eq!(default_prefix(kind, " My local endpoint! "), expected);
        }
        assert_eq!(default_prefix("compatible", "***"), "custom");
        assert_eq!(default_prefix("compatible", &"a".repeat(100)).len(), 64);
        for prefix in ["az", "az2", "my-local", "1"] {
            assert!(validate_prefix(prefix).is_ok());
        }
        for prefix in ["", "AZ", "a/b", "-az", "a b", "é"] {
            assert!(validate_prefix(prefix).is_err());
        }
        assert!(validate_prefix(&"a".repeat(65)).is_err());
        assert!(validate_prefix(&"a".repeat(64)).is_ok());
    }
}
