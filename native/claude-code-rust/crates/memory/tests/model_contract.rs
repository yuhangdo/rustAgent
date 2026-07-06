use agent_memory::{MemoryKind, MemoryRecord, MemoryScope, RecallQuery};

#[test]
fn records_require_content_valid_confidence_and_a_non_secret_payload() {
    assert!(
        MemoryRecord::builder(MemoryScope::project("rust-agent"), MemoryKind::Fact, "")
            .build()
            .is_err()
    );
    assert!(MemoryRecord::builder(
        MemoryScope::project("rust-agent"),
        MemoryKind::Fact,
        "OPENAI_API_KEY=sk-secret"
    )
    .build()
    .is_err());
    assert!(MemoryRecord::builder(
        MemoryScope::project("rust-agent"),
        MemoryKind::Fact,
        "Use NDK 27"
    )
    .confidence(1.2)
    .build()
    .is_err());
}

#[test]
fn valid_records_keep_scope_kind_sources_and_superseded_ids() {
    let previous = agent_memory::MemoryId::new("previous");
    let record = MemoryRecord::builder(
        MemoryScope::project("rust-agent"),
        MemoryKind::Procedure,
        "Run cargo test before merging",
    )
    .confidence(0.9)
    .importance(0.8)
    .tag("verification")
    .source("session:s1:event:e1")
    .supersedes(previous.clone())
    .build()
    .unwrap();

    assert_eq!(record.scope, MemoryScope::project("rust-agent"));
    assert_eq!(record.kind, MemoryKind::Procedure);
    assert_eq!(record.sources, vec!["session:s1:event:e1"]);
    assert_eq!(record.supersedes, vec![previous]);
}

#[test]
fn recall_queries_require_scope_and_bound_limits() {
    assert!(RecallQuery::new("build", vec![]).is_err());
    assert!(RecallQuery::new("", vec![MemoryScope::project("rust-agent")]).is_err());

    let query = RecallQuery::new("build", vec![MemoryScope::project("rust-agent")])
        .unwrap()
        .with_limit(500)
        .with_token_budget(0)
        .with_min_score(1.5);

    assert_eq!(query.limit, 20);
    assert_eq!(query.token_budget, 1);
    assert_eq!(query.min_score, 1.0);
}
