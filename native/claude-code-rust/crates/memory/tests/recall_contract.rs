use agent_memory::{
    MemoryKind, MemoryRecord, MemoryScope, MemoryService, RecallQuery, SqliteMemoryStore,
};
use chrono::{TimeZone, Utc};

async fn remember(
    store: &SqliteMemoryStore,
    scope: MemoryScope,
    content: &str,
    embedding: Vec<f32>,
    confidence: f32,
    importance: f32,
    timestamp: i64,
) {
    store
        .remember(
            MemoryRecord::builder(scope, MemoryKind::Procedure, content)
                .embedding(embedding)
                .confidence(confidence)
                .importance(importance)
                .recorded_at(Utc.timestamp_opt(timestamp, 0).unwrap())
                .build()
                .unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn lexical_and_vector_ranks_are_fused_without_cross_scope_leaks() {
    let store = SqliteMemoryStore::open_in_memory().unwrap();
    let scope_a = MemoryScope::project("a");
    let scope_b = MemoryScope::project("b");
    remember(
        &store,
        scope_a.clone(),
        "rollback with deployctl",
        vec![1.0, 0.0],
        0.9,
        0.9,
        10,
    )
    .await;
    remember(
        &store,
        scope_a.clone(),
        "inspect deployment history",
        vec![0.9, 0.1],
        0.9,
        0.7,
        20,
    )
    .await;
    remember(
        &store,
        scope_b,
        "rollback secret tenant",
        vec![1.0, 0.0],
        1.0,
        1.0,
        30,
    )
    .await;

    let result = store
        .recall(
            RecallQuery::new("rollback", vec![scope_a])
                .unwrap()
                .with_embedding(vec![1.0, 0.0])
                .with_min_score(0.2),
        )
        .await
        .unwrap();

    assert_eq!(result.evidence.len(), 2);
    assert_eq!(result.evidence[0].record.content, "rollback with deployctl");
    assert_eq!(
        result.evidence[1].record.content,
        "inspect deployment history"
    );
    assert!(result
        .evidence
        .iter()
        .all(|item| !item.record.content.contains("secret tenant")));
}

#[tokio::test]
async fn low_confidence_matching_candidates_are_rejected() {
    let store = SqliteMemoryStore::open_in_memory().unwrap();
    let scope = MemoryScope::project("a");
    remember(
        &store,
        scope.clone(),
        "build note from an unverified run",
        vec![1.0, 0.0],
        0.1,
        0.1,
        10,
    )
    .await;

    let result = store
        .recall(
            RecallQuery::new("build note", vec![scope])
                .unwrap()
                .with_embedding(vec![0.0, 1.0])
                .with_min_score(0.8),
        )
        .await
        .unwrap();

    assert!(result.evidence.is_empty());
    assert_eq!(result.rejected_candidates, 1);
}

#[tokio::test]
async fn evidence_selection_obeys_budget_then_presents_chronologically() {
    let store = SqliteMemoryStore::open_in_memory().unwrap();
    let scope = MemoryScope::project("a");
    for (content, timestamp, importance) in [
        ("deploy rollback alpha command", 30, 0.7),
        ("deploy rollback beta command", 10, 0.9),
        ("deploy rollback gamma command", 20, 0.8),
    ] {
        remember(
            &store,
            scope.clone(),
            content,
            vec![1.0, 0.0],
            0.9,
            importance,
            timestamp,
        )
        .await;
    }

    let result = store
        .recall(
            RecallQuery::new("deploy rollback", vec![scope])
                .unwrap()
                .with_embedding(vec![1.0, 0.0])
                .with_token_budget(16),
        )
        .await
        .unwrap();

    assert!(result.estimated_tokens <= 16);
    assert_eq!(result.evidence.len(), 2);
    assert!(result
        .evidence
        .windows(2)
        .all(|pair| pair[0].record.recorded_at <= pair[1].record.recorded_at));
}

#[tokio::test]
async fn subqueries_open_an_additional_lexical_recall_path() {
    let store = SqliteMemoryStore::open_in_memory().unwrap();
    let scope = MemoryScope::project("a");
    remember(
        &store,
        scope.clone(),
        "NDK 27 is required by the Android bridge",
        vec![1.0],
        0.9,
        0.8,
        10,
    )
    .await;

    let result = store
        .recall(
            RecallQuery::new("mobile native compiler", vec![scope])
                .unwrap()
                .with_subquery("Android NDK"),
        )
        .await
        .unwrap();
    assert_eq!(result.evidence.len(), 1);
}
