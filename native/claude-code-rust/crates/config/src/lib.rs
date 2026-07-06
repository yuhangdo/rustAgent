//! Versioned configuration owned by the agent workspace.

pub mod api;
pub mod mcp;

use std::path::{Path, PathBuf};

pub use api::{
    api_key_env_candidates_for_base_url, openrouter_headers_for, ApiConfig,
    DEFAULT_GEMINI_OPENAI_BASE_URL, DEFAULT_OPENROUTER_BASE_URL, GEMINI_API_KEY_ENV,
    OPENROUTER_API_KEY_ENV, OPENROUTER_DEFAULT_TITLE, OPENROUTER_HTTP_REFERER_ENV,
    OPENROUTER_X_TITLE_ENV,
};
pub use mcp::{McpClientTransportKind, McpConfig, McpServerStatus};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("configuration I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("configuration JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unknown setting: {0}")]
    UnknownSetting(String),
    #[error("configuration path has no parent: {0}")]
    MissingParent(PathBuf),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "current_schema_version")]
    pub schema_version: u32,
    pub api: ApiConfig,
    #[serde(default)]
    pub mcp_servers: Vec<McpConfig>,
    pub model: String,
    pub verbose: bool,
    pub working_dir: PathBuf,
    pub memory: MemorySettings,
    pub voice: VoiceSettings,
    pub plugins: PluginSettings,
    #[serde(default)]
    pub safety: SafetySettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_memory_database_path", alias = "path")]
    pub database_path: PathBuf,
    #[serde(default)]
    pub auto_memory_directory: Option<PathBuf>,
    #[serde(default = "default_consolidation_interval")]
    pub consolidation_interval: u64,
    #[serde(default = "default_max_memories")]
    pub max_memories: usize,
    #[serde(default = "default_recall_limit")]
    pub recall_limit: usize,
    #[serde(default = "default_min_relevance")]
    pub min_relevance: f32,
    #[serde(default = "default_evidence_token_budget")]
    pub evidence_token_budget: usize,
    #[serde(default = "default_true")]
    pub projection_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSettings {
    pub enabled: bool,
    pub push_to_talk: bool,
    pub silence_threshold: f32,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSettings {
    pub enabled: bool,
    pub plugin_dir: PathBuf,
    pub auto_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetySettings {
    #[serde(default)]
    pub auto_mode: bool,
    #[serde(default)]
    pub auto_mode_circuit_breaker: bool,
    #[serde(default = "default_auto_mode_stage")]
    pub auto_mode_stage: String,
    #[serde(default)]
    pub auto_mode_allow_rules: Vec<String>,
    #[serde(default)]
    pub auto_mode_deny_rules: Vec<String>,
    #[serde(default)]
    pub auto_mode_environment: Vec<String>,
}

impl Default for SafetySettings {
    fn default() -> Self {
        Self {
            auto_mode: false,
            auto_mode_circuit_breaker: false,
            auto_mode_stage: default_auto_mode_stage(),
            auto_mode_allow_rules: Vec::new(),
            auto_mode_deny_rules: Vec::new(),
            auto_mode_environment: Vec::new(),
        }
    }
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            database_path: default_memory_database_path(),
            auto_memory_directory: None,
            consolidation_interval: default_consolidation_interval(),
            max_memories: default_max_memories(),
            recall_limit: default_recall_limit(),
            min_relevance: default_min_relevance(),
            evidence_token_budget: default_evidence_token_budget(),
            projection_enabled: true,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let config_dir = home.join(".claude-code");
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            api: ApiConfig::default(),
            mcp_servers: Vec::new(),
            model: "sonnet".to_string(),
            verbose: false,
            working_dir: PathBuf::from("."),
            memory: MemorySettings {
                database_path: config_dir.join("memory.db"),
                ..MemorySettings::default()
            },
            voice: VoiceSettings {
                enabled: false,
                push_to_talk: false,
                silence_threshold: 0.01,
                sample_rate: 16_000,
            },
            plugins: PluginSettings {
                enabled: true,
                plugin_dir: config_dir.join("plugins"),
                auto_update: true,
            },
            safety: SafetySettings::default(),
        }
    }
}

impl Settings {
    pub fn load() -> Result<Self, ConfigError> {
        Self::load_from(default_config_path())
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        if !path.exists() {
            let settings = Self::default();
            settings.save_to(path)?;
            return Ok(settings);
        }
        let content = std::fs::read_to_string(path)?;
        let mut settings: Self = serde_json::from_str(&content)?;
        settings.schema_version = CONFIG_SCHEMA_VERSION;
        Ok(settings)
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(default_config_path())
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let parent = path
            .parent()
            .ok_or_else(|| ConfigError::MissingParent(path.to_path_buf()))?;
        std::fs::create_dir_all(parent)?;
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn set(key: &str, value: &str) -> Result<(), ConfigError> {
        let mut settings = Self::load()?;
        Self::set_in_memory(&mut settings, key, value)?;
        settings.save()
    }

    pub fn set_in_memory(settings: &mut Self, key: &str, value: &str) -> Result<(), ConfigError> {
        match key {
            "model" => settings.model = value.to_string(),
            "verbose" => settings.verbose = value.parse().unwrap_or(false),
            "api_key" => settings.api.api_key = Some(value.to_string()),
            "base_url" => settings.api.base_url = value.to_string(),
            "max_tokens" => settings.api.max_tokens = value.parse().unwrap_or(4096),
            "timeout" => settings.api.timeout = value.parse().unwrap_or(120),
            "streaming" => settings.api.streaming = value.parse().unwrap_or(true),
            "openrouter.referer" => settings.api.openrouter_referer = optional_non_empty(value),
            "openrouter.title" => settings.api.openrouter_title = optional_non_empty(value),
            "proxy_url" | "api.proxy_url" => settings.api.proxy_url = optional_non_empty(value),
            "reasoning_effort" | "api.reasoning_effort" => {
                settings.api.reasoning_effort = optional_non_empty(value);
            }
            "memory.enabled" => settings.memory.enabled = value.parse().unwrap_or(true),
            "voice.enabled" => settings.voice.enabled = value.parse().unwrap_or(false),
            "safety.auto_mode" => settings.safety.auto_mode = value.parse().unwrap_or(false),
            "safety.auto_mode_circuit_breaker" => {
                settings.safety.auto_mode_circuit_breaker = value.parse().unwrap_or(false);
            }
            "safety.auto_mode_stage" => settings.safety.auto_mode_stage = value.to_string(),
            _ => return Err(ConfigError::UnknownSetting(key.to_string())),
        }
        Ok(())
    }

    pub fn configure_openrouter(
        &mut self,
        model: impl Into<String>,
        referer: Option<String>,
        title: Option<String>,
    ) {
        self.model = model.into();
        self.api.base_url = DEFAULT_OPENROUTER_BASE_URL.to_string();
        self.api.api_key = None;
        self.api.openrouter_referer = referer.filter(|value| !value.trim().is_empty());
        self.api.openrouter_title = title.filter(|value| !value.trim().is_empty());
    }

    pub fn configure_gemini(&mut self, model: impl Into<String>) {
        self.model = model.into();
        self.api.base_url = DEFAULT_GEMINI_OPENAI_BASE_URL.to_string();
        self.api.api_key = None;
    }

    pub fn redacted_for_display(&self) -> Self {
        let mut settings = self.clone();
        if settings.api.api_key.is_some() {
            settings.api.api_key = Some("[redacted]".to_string());
        }
        settings
    }

    pub fn reset() -> Result<(), ConfigError> {
        Self::default().save()
    }
}

fn current_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_memory_database_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude-code")
        .join("memory.db")
}

fn default_consolidation_interval() -> u64 {
    24
}

fn default_max_memories() -> usize {
    1_000
}

fn default_recall_limit() -> usize {
    8
}

fn default_min_relevance() -> f32 {
    0.35
}

fn default_evidence_token_budget() -> usize {
    4_000
}

fn default_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude-code")
        .join("settings.json")
}

fn default_auto_mode_stage() -> String {
    "both".to_string()
}

fn optional_non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
