use agent_gateway::{build_chat_completions_url, ApiClient};
use agent_protocol::{provider_kind_for_base_url, ModelGateway, ProviderKind};

fn assert_model_gateway<T: ModelGateway>() {}

#[test]
fn api_client_implements_the_provider_independent_gateway_port() {
    assert_model_gateway::<ApiClient>();
}

#[test]
fn provider_detection_and_endpoint_building_are_stable() {
    assert_eq!(
        provider_kind_for_base_url("https://api.anthropic.com"),
        ProviderKind::AnthropicNative
    );
    assert_eq!(
        provider_kind_for_base_url("https://openrouter.ai/api/v1"),
        ProviderKind::OpenRouterCompatible
    );
    assert_eq!(
        build_chat_completions_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/chat/completions"
    );
}
