use agent_memory::{
    EpisodeQuery, MemoryEpisode, MemoryId, MemoryKind, MemoryRecord, MemoryScope, MemoryService,
    MemoryStatus, RecallQuery, SqliteMemoryStore,
};
use chrono::{TimeZone, Utc};

fn at(seconds: i64) -> chrono::DateTime<Utc> {
    Utc.timestamp_opt(seconds, 0).unwrap()
}

#[tokio::test]
async fn superseding_a_fact_closes_the_old_validity_window() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    let old = store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("rust-agent"),
                MemoryKind::Fact,
                "Rust 1.80 is required",
            )
            .id(MemoryId::new("old"))
            .valid_from(at(10))
            .recorded_at(at(10))
            .build()
            .unwrap(),
        )
        .await
        .unwrap();
    let new = store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("rust-agent"),
                MemoryKind::Fact,
                "Rust 1.90 is required",
            )
            .id(MemoryId::new("new"))
            .valid_from(at(20))
            .recorded_at(at(20))
            .supersedes(old.id.clone())
            .build()
            .unwrap(),
        )
        .await
        .unwrap();

    let old = store.get(&old.id).await.unwrap().unwrap();
    assert_eq!(old.status, MemoryStatus::Superseded);
    assert_eq!(old.valid_to, new.valid_from);

    let historical = store
        .recall(
            RecallQuery::new("Rust required", vec![MemoryScope::project("rust-agent")])
                .unwrap()
                .as_of(at(15)),
        )
        .await
        .unwrap();
    assert_eq!(historical.evidence[0].record.id, MemoryId::new("old"));
}

#[tokio::test]
async fn lexical_search_is_scope_isolated_and_survives_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("memory.sqlite3");
    let store = SqliteMemoryStore::open(&path).unwrap();
    store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("a"),
                MemoryKind::Procedure,
                "Android builds require NDK 27",
            )
            .build()
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("b"),
                MemoryKind::Procedure,
                "Android builds require NDK 25",
            )
            .build()
            .unwrap(),
        )
        .await
        .unwrap();
    drop(store);

    let reopened = SqliteMemoryStore::open(path).unwrap();
    let result = reopened
        .recall(RecallQuery::new("Android NDK", vec![MemoryScope::project("a")]).unwrap())
        .await
        .unwrap();
    assert_eq!(result.evidence.len(), 1);
    assert!(result.evidence[0].record.content.contains("27"));
}

#[tokio::test]
async fn episodes_are_append_only_and_scope_searchable() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    store
        .append_episode(
            MemoryEpisode::new(
                MemoryScope::project("a"),
                "session-1",
                "cargo clippy found a warning",
            )
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .append_episode(
            MemoryEpisode::new(
                MemoryScope::project("b"),
                "session-2",
                "cargo clippy was clean",
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let episodes = store
        .search_episodes(
            EpisodeQuery::new("clippy warning", vec![MemoryScope::project("a")]).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].session_id, "session-1");
}

#[tokio::test]
async fn forget_is_soft_and_removes_the_record_from_recall() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    let record = store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("a"),
                MemoryKind::Fact,
                "temporary deployment fact",
            )
            .build()
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .forget(&record.id, "user requested deletion")
        .await
        .unwrap();

    let stored = store.get(&record.id).await.unwrap().unwrap();
    assert_eq!(stored.status, MemoryStatus::Forgotten);
    let recalled = store
        .recall(RecallQuery::new("deployment fact", vec![MemoryScope::project("a")]).unwrap())
        .await
        .unwrap();
    assert!(recalled.evidence.is_empty());
}

#[tokio::test]
async fn active_records_can_be_listed_for_a_projection_without_scope_leaks() {
    let store = SqliteMemoryStore::open_in_memory().unwrap();
    let kept = store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("a"),
                MemoryKind::Fact,
                "visible project fact",
            )
            .build()
            .unwrap(),
        )
        .await
        .unwrap();
    store
        .remember(
            MemoryRecord::builder(
                MemoryScope::project("b"),
                MemoryKind::Fact,
                "other project fact",
            )
            .build()
            .unwrap(),
        )
        .await
        .unwrap();

    let listed = store
        .list_active(&[MemoryScope::project("a")])
        .await
        .unwrap();
    assert_eq!(listed, vec![kept]);
}
