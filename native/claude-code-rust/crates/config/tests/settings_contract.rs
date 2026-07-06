use std::fs;

use agent_config::{
    api_key_env_candidates_for_base_url, McpClientTransportKind, McpConfig, Settings,
    CONFIG_SCHEMA_VERSION, GEMINI_API_KEY_ENV, OPENROUTER_API_KEY_ENV,
};

#[test]
fn old_settings_without_schema_version_load_as_current() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let mut json = serde_json::to_value(Settings::default()).unwrap();
    json.as_object_mut().unwrap().remove("schema_version");
    fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

    let loaded = Settings::load_from(&path).unwrap();

    assert_eq!(loaded.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(loaded.model, "sonnet");
}

#[test]
fn legacy_memory_settings_gain_hybrid_recall_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let mut json = serde_json::to_value(Settings::default()).unwrap();
    let memory = json["memory"].as_object_mut().unwrap();
    let legacy_path = memory.remove("database_path").unwrap();
    memory.insert("path".into(), legacy_path.clone());
    for field in [
        "recall_limit",
        "min_relevance",
        "evidence_token_budget",
        "projection_enabled",
    ] {
        memory.remove(field);
    }
    fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

    let loaded = Settings::load_from(&path).unwrap();

    assert_eq!(
        loaded.memory.database_path,
        std::path::PathBuf::from(legacy_path.as_str().unwrap())
    );
    assert_eq!(loaded.memory.recall_limit, 8);
    assert_eq!(loaded.memory.min_relevance, 0.35);
    assert_eq!(loaded.memory.evidence_token_budget, 4_000);
    assert!(loaded.memory.projection_enabled);
}

#[test]
fn settings_round_trip_and_redact_secrets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nested/settings.json");
    let mut settings = Settings::default();
    settings.api.api_key = Some("secret".to_string());
    settings.mcp_servers.push(McpConfig::streamable_http(
        "docs",
        "https://example.com/mcp",
    ));

    settings.save_to(&path).unwrap();
    let loaded = Settings::load_from(&path).unwrap();

    assert_eq!(
        loaded.mcp_servers[0].transport,
        McpClientTransportKind::StreamableHttp
    );
    assert_eq!(
        loaded.redacted_for_display().api.api_key.as_deref(),
        Some("[redacted]")
    );
}

#[test]
fn provider_specific_environment_order_is_preserved() {
    assert_eq!(
        api_key_env_candidates_for_base_url("https://openrouter.ai/api/v1")[0],
        OPENROUTER_API_KEY_ENV
    );
    assert_eq!(
        api_key_env_candidates_for_base_url(
            "https://generativelanguage.googleapis.com/v1beta/openai"
        )[0],
        GEMINI_API_KEY_ENV
    );
}
