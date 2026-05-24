use claude_code_rs::api::{
    build_chat_completions_url, openrouter_headers_for, GEMINI_API_KEY_ENV, OPENROUTER_API_KEY_ENV,
    OPENROUTER_DEFAULT_TITLE, OPENROUTER_HTTP_REFERER_ENV, OPENROUTER_X_TITLE_ENV,
};
use claude_code_rs::config::ApiConfig;
use claude_code_rs::{
    provider_kind_for_base_url, ProviderKind, Settings, DEFAULT_GEMINI_OPENAI_BASE_URL,
    DEFAULT_OPENROUTER_BASE_URL,
};

#[test]
fn provider_kind_detects_openrouter_urls() {
    assert_eq!(
        provider_kind_for_base_url("https://openrouter.ai/api/v1"),
        ProviderKind::OpenRouterCompatible
    );
    assert_eq!(
        provider_kind_for_base_url("https://OPENROUTER.AI/api/v1/chat/completions"),
        ProviderKind::OpenRouterCompatible
    );
}

#[test]
fn gemini_profile_sets_openai_compatible_endpoint_without_storing_api_key() {
    let mut settings = Settings::default();
    settings.api.api_key = Some("AIza-should-not-be-kept".to_string());

    settings.configure_gemini("gemini-2.5-flash");

    assert_eq!(settings.model, "gemini-2.5-flash");
    assert_eq!(settings.api.base_url, DEFAULT_GEMINI_OPENAI_BASE_URL);
    assert_eq!(settings.api.api_key, None);
    assert_eq!(
        build_chat_completions_url(DEFAULT_GEMINI_OPENAI_BASE_URL),
        "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
    );
}

#[test]
fn openrouter_profile_sets_runtime_without_storing_api_key() {
    let mut settings = Settings::default();
    settings.api.api_key = Some("sk-should-not-be-kept".to_string());

    settings.configure_openrouter(
        "openrouter/auto",
        Some("https://local.example".to_string()),
        Some("Rust Agent Local".to_string()),
    );

    assert_eq!(settings.model, "openrouter/auto");
    assert_eq!(settings.api.base_url, DEFAULT_OPENROUTER_BASE_URL);
    assert_eq!(
        settings.api.openrouter_referer.as_deref(),
        Some("https://local.example")
    );
    assert_eq!(
        settings.api.openrouter_title.as_deref(),
        Some("Rust Agent Local")
    );
    assert_eq!(settings.api.api_key, None);
}

#[test]
fn openrouter_headers_are_only_added_for_openrouter_urls() {
    let headers = openrouter_headers_for(
        "https://openrouter.ai/api/v1",
        Some("https://configured.example"),
        Some("Configured App"),
        None,
        None,
    );

    assert_eq!(
        headers,
        vec![
            ("HTTP-Referer", "https://configured.example".to_string()),
            ("X-Title", "Configured App".to_string())
        ]
    );

    assert!(openrouter_headers_for(
        "https://api.deepseek.com",
        Some("https://configured.example"),
        Some("Configured App"),
        None,
        None,
    )
    .is_empty());
}

#[test]
fn openrouter_header_environment_values_override_configured_values() {
    let headers = openrouter_headers_for(
        "https://openrouter.ai/api/v1",
        Some("https://configured.example"),
        Some("Configured App"),
        Some("https://env.example"),
        Some("Env App"),
    );

    assert_eq!(
        headers,
        vec![
            ("HTTP-Referer", "https://env.example".to_string()),
            ("X-Title", "Env App".to_string())
        ]
    );
}

#[test]
fn openrouter_title_defaults_when_no_title_is_configured() {
    let headers = openrouter_headers_for("https://openrouter.ai/api/v1", None, None, None, None);

    assert_eq!(
        headers,
        vec![("X-Title", OPENROUTER_DEFAULT_TITLE.to_string())]
    );
}

#[test]
fn openrouter_api_key_is_first_for_openrouter_base_urls() {
    let config = ApiConfig {
        base_url: DEFAULT_OPENROUTER_BASE_URL.to_string(),
        ..ApiConfig::default()
    };

    assert_eq!(config.api_key_env_candidates()[0], OPENROUTER_API_KEY_ENV);
    assert!(
        config
            .api_key_env_candidates()
            .contains(&OPENROUTER_HTTP_REFERER_ENV)
            == false
    );
    assert_ne!(OPENROUTER_API_KEY_ENV, OPENROUTER_X_TITLE_ENV);
}

#[test]
fn gemini_api_key_is_first_for_gemini_base_urls() {
    let config = ApiConfig {
        base_url: DEFAULT_GEMINI_OPENAI_BASE_URL.to_string(),
        ..ApiConfig::default()
    };

    assert_eq!(config.api_key_env_candidates()[0], GEMINI_API_KEY_ENV);
}

#[test]
fn proxy_url_can_be_configured_without_touching_api_key() {
    let mut settings = Settings::default();
    settings.api.api_key = Some("secret".to_string());

    Settings::set_in_memory(&mut settings, "proxy_url", "http://127.0.0.1:9674")
        .expect("set proxy url");

    assert_eq!(
        settings.api.proxy_url.as_deref(),
        Some("http://127.0.0.1:9674")
    );
    assert_eq!(settings.api.api_key.as_deref(), Some("secret"));
}
