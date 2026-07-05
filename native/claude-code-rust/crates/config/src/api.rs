//! API Configuration

use serde::{Deserialize, Serialize};

pub const DEFAULT_OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const DEFAULT_GEMINI_OPENAI_BASE_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai";
pub const OPENROUTER_API_KEY_ENV: &str = "OPENROUTER_API_KEY";
pub const OPENROUTER_HTTP_REFERER_ENV: &str = "OPENROUTER_HTTP_REFERER";
pub const OPENROUTER_X_TITLE_ENV: &str = "OPENROUTER_X_TITLE";
pub const OPENROUTER_DEFAULT_TITLE: &str = "claude-code-rust";
pub const GEMINI_API_KEY_ENV: &str = "GEMINI_API_KEY";
const ANTHROPIC_API_KEY_ENV: &str = "ANTHROPIC_API_KEY";
const DASHSCOPE_API_KEY_ENV: &str = "DASHSCOPE_API_KEY";
const DEEPSEEK_API_KEY_ENV: &str = "DEEPSEEK_API_KEY";
const OPENAI_API_KEY_ENV: &str = "OPENAI_API_KEY";
const FALLBACK_API_KEY_ENV_ORDER: &[&str] = &[
    OPENAI_API_KEY_ENV,
    ANTHROPIC_API_KEY_ENV,
    DASHSCOPE_API_KEY_ENV,
    DEEPSEEK_API_KEY_ENV,
    OPENROUTER_API_KEY_ENV,
    GEMINI_API_KEY_ENV,
];
const OPENROUTER_API_KEY_ENV_ORDER: &[&str] = &[OPENROUTER_API_KEY_ENV];
const GEMINI_API_KEY_ENV_ORDER: &[&str] = &[GEMINI_API_KEY_ENV];
const ANTHROPIC_API_KEY_ENV_ORDER: &[&str] = &[ANTHROPIC_API_KEY_ENV];
const DASHSCOPE_API_KEY_ENV_ORDER: &[&str] = &[DASHSCOPE_API_KEY_ENV];
const DEEPSEEK_API_KEY_ENV_ORDER: &[&str] = &[DEEPSEEK_API_KEY_ENV];

/// Anthropic API configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiConfig {
    /// API key (can be set via environment variable)
    pub api_key: Option<String>,
    /// Base URL for API requests
    pub base_url: String,
    /// Maximum tokens per request
    pub max_tokens: usize,
    /// Request timeout in seconds
    pub timeout: u64,
    /// Enable streaming responses
    pub streaming: bool,
    /// Beta headers to include
    pub beta_headers: Vec<String>,
    /// Optional OpenRouter attribution URL, sent as HTTP-Referer
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_referer: Option<String>,
    /// Optional OpenRouter attribution title, sent as X-Title
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_title: Option<String>,
    /// Optional HTTP(S) proxy URL for local command-line environments
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// Default reasoning effort used when CLI thinking mode is enabled
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            base_url: std::env::var("API_BASE_URL")
                .unwrap_or_else(|_| "https://api.anthropic.com".to_string()),
            max_tokens: 4096,
            timeout: 120,
            streaming: true,
            beta_headers: vec![],
            openrouter_referer: None,
            openrouter_title: None,
            proxy_url: None,
            reasoning_effort: Some("high".to_string()),
        }
    }
}

impl ApiConfig {
    /// Get the API key, checking environment variable first
    pub fn get_api_key(&self) -> Option<String> {
        for env_name in self.api_key_env_candidates() {
            if let Ok(value) = std::env::var(env_name) {
                if !value.trim().is_empty() {
                    return Some(value);
                }
            }
        }
        self.api_key.clone().filter(|key| !key.trim().is_empty())
    }

    /// Get the base URL, checking environment variable first
    pub fn get_base_url(&self) -> String {
        std::env::var("API_BASE_URL").unwrap_or_else(|_| self.base_url.clone())
    }

    /// Get the model ID for the given model name
    pub fn get_model_id(&self, model: &str) -> String {
        match model {
            "opus" => "claude-3-opus-20240229".to_string(),
            "sonnet" => "claude-3-5-sonnet-20241022".to_string(),
            "haiku" => "claude-3-5-haiku-20241022".to_string(),
            _ => model.to_string(),
        }
    }

    pub fn api_key_env_candidates(&self) -> &'static [&'static str] {
        api_key_env_candidates_for_base_url(&self.get_base_url())
    }

    pub fn openrouter_headers(&self) -> Vec<(&'static str, String)> {
        let env_referer = std::env::var(OPENROUTER_HTTP_REFERER_ENV).ok();
        let env_title = std::env::var(OPENROUTER_X_TITLE_ENV).ok();
        openrouter_headers_for(
            &self.get_base_url(),
            self.openrouter_referer.as_deref(),
            self.openrouter_title.as_deref(),
            env_referer.as_deref(),
            env_title.as_deref(),
        )
    }

    pub fn get_proxy_url(&self) -> Option<String> {
        std::env::var("CLAUDE_CODE_PROXY_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("HTTPS_PROXY")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .or_else(|| {
                std::env::var("HTTP_PROXY")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .or_else(|| {
                self.proxy_url
                    .clone()
                    .filter(|value| !value.trim().is_empty())
            })
    }
}

pub fn api_key_env_candidates_for_base_url(base_url: &str) -> &'static [&'static str] {
    let normalized = base_url.to_ascii_lowercase();
    if normalized.contains("openrouter.ai") {
        OPENROUTER_API_KEY_ENV_ORDER
    } else if normalized.contains("generativelanguage.googleapis.com")
        || normalized.contains("gemini")
    {
        GEMINI_API_KEY_ENV_ORDER
    } else if normalized.contains("anthropic.com") {
        ANTHROPIC_API_KEY_ENV_ORDER
    } else if normalized.contains("dashscope") || normalized.contains("aliyuncs.com") {
        DASHSCOPE_API_KEY_ENV_ORDER
    } else if normalized.contains("deepseek.com") {
        DEEPSEEK_API_KEY_ENV_ORDER
    } else {
        FALLBACK_API_KEY_ENV_ORDER
    }
}

pub fn openrouter_headers_for(
    base_url: &str,
    configured_referer: Option<&str>,
    configured_title: Option<&str>,
    env_referer: Option<&str>,
    env_title: Option<&str>,
) -> Vec<(&'static str, String)> {
    if !base_url.to_ascii_lowercase().contains("openrouter.ai") {
        return Vec::new();
    }

    let mut headers = Vec::new();
    if let Some(referer) = first_non_empty(env_referer, configured_referer) {
        headers.push(("HTTP-Referer", referer.to_string()));
    }

    let title = first_non_empty(env_title, configured_title).unwrap_or(OPENROUTER_DEFAULT_TITLE);
    headers.push(("X-Title", title.to_string()));
    headers
}

fn first_non_empty<'a>(first: Option<&'a str>, second: Option<&'a str>) -> Option<&'a str> {
    first
        .filter(|value| !value.trim().is_empty())
        .or_else(|| second.filter(|value| !value.trim().is_empty()))
}
