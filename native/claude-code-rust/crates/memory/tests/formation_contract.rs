use std::sync::Arc;

use agent_memory::{
    MemoryCandidate, MemoryError, MemoryExtractor, MemoryFormationService, MemoryKind,
    MemoryScope, MemoryService, SqliteMemoryStore,
};
use async_trait::async_trait;

struct CandidateExtractor;

#[async_trait]
impl MemoryExtractor for CandidateExtractor {
    async fn extract(
        &self,
        episode: &agent_memory::MemoryEpisode,
    ) -> Result<Vec<MemoryCandidate>, MemoryError> {
        Ok(vec![
            MemoryCandidate {
                scope: episode.scope.clone(),
                kind: MemoryKind::Fact,
                content: "Android builds require NDK 27".into(),
                confidence: 0.9,
                importance: 0.8,
                sources: vec![format!("episode:{}", episode.id)],
                supersedes: Vec::new(),
            },
            MemoryCandidate {
                scope: episode.scope.clone(),
                kind: MemoryKind::Preference,
                content: "OPENAI_API_KEY=sk-must-not-persist".into(),
                confidence: 1.0,
                importance: 1.0,
                sources: vec![format!("episode:{}", episode.id)],
                supersedes: Vec::new(),
            },
        ])
    }
}

struct FailingExtractor;

#[async_trait]
impl MemoryExtractor for FailingExtractor {
    async fn extract(
        &self,
        _episode: &agent_memory::MemoryEpisode,
    ) -> Result<Vec<MemoryCandidate>, MemoryError> {
        Err(MemoryError::Extraction("provider unavailable".into()))
    }
}

#[tokio::test]
async fn formation_stores_valid_candidates_and_rejects_secrets() {
    let store = Arc::new(SqliteMemoryStore::open_in_memory().unwrap());
    let service = MemoryFormationService::new(store.clone(), Arc::new(CandidateExtractor));
    let episode = agent_memory::MemoryEpisode::new(
        MemoryScope::project("rust-agent"),
        "session-1",
        "The Android build succeeded after selecting NDK 27",
    )
    .unwrap();

    let report = service.form(&episode).await.unwrap();
    assert_eq!(report.stored.len(), 1);
    assert_eq!(report.rejected_candidates, 1);
    let records = store
        .list_active(&[MemoryScope::project("rust-agent")])
        .await
        .unwrap();
    assert_eq!(records.len(), 1);
    assert!(records[0].content.contains("NDK 27"));
}

#[tokio::test]
async fn extractor_failure_does_not_store_partial_memories() {
    let store = Arc::new(SqliteMemoryStore::open_in_memory().unwrap());
    let service = MemoryFormationService::new(store.clone(), Arc::new(FailingExtractor));
    let episode = agent_memory::MemoryEpisode::new(
        MemoryScope::project("rust-agent"),
        "session-1",
        "A valid episode",
    )
    .unwrap();

    assert!(service.form(&episode).await.is_err());
    assert!(store
        .list_active(&[MemoryScope::project("rust-agent")])
        .await
        .unwrap()
        .is_empty());
}
