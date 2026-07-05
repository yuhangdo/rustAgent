use agent_context::{
    CompactionLevel, ContextEngine, ContextRequest, DefaultContextEngine, PromptSection,
};
use agent_protocol::{Message, MessageRole, ModelProfile};

fn profile(context_window: usize) -> ModelProfile {
    ModelProfile::new("test", context_window, 128)
}

#[test]
fn sections_are_stably_ordered_by_priority() {
    let engine = DefaultContextEngine::default();
    let request = ContextRequest::new(profile(4_000))
        .with_section(PromptSection::new("project", 50, "project rules"))
        .with_section(PromptSection::new("identity", 100, "agent identity"))
        .with_message(Message::new(MessageRole::User, "hello"));

    let prepared = engine.prepare(request).expect("context should fit");

    assert_eq!(prepared.system, "agent identity\n\nproject rules");
    assert_eq!(prepared.compaction, CompactionLevel::None);
}

#[test]
fn oversized_tool_results_use_micro_compaction_first() {
    let engine = DefaultContextEngine::default();
    let request = ContextRequest::new(profile(500))
        .with_message(Message::new(MessageRole::Tool, "x".repeat(2_000)))
        .with_message(Message::new(MessageRole::User, "continue"));

    let prepared = engine.prepare(request).expect("micro compact should fit");

    assert_eq!(prepared.compaction, CompactionLevel::Micro);
    assert!(prepared.messages[0]
        .content
        .contains("compacted tool result"));
}

#[test]
fn history_compaction_keeps_recent_turns() {
    let engine = DefaultContextEngine::default();
    let mut request = ContextRequest::new(profile(700));
    for index in 0..20 {
        request = request.with_message(Message::new(
            if index % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            },
            format!("turn-{index} {}", "detail ".repeat(40)),
        ));
    }

    let prepared = engine.prepare(request).expect("session compact should fit");

    assert_eq!(prepared.compaction, CompactionLevel::Session);
    assert!(prepared.dropped_messages > 0);
    assert!(prepared
        .messages
        .last()
        .unwrap()
        .content
        .starts_with("turn-19"));
}

#[test]
fn an_unshrinkable_latest_message_is_context_blocked() {
    let engine = DefaultContextEngine::default();
    let request = ContextRequest::new(profile(200))
        .with_message(Message::new(MessageRole::User, "x".repeat(2_000)));

    let error = engine
        .prepare(request)
        .expect_err("latest input cannot be dropped");

    assert_eq!(error.code, "context_blocked");
}
