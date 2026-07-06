use async_trait::async_trait;

use crate::{
    EpisodeQuery, MemoryCandidate, MemoryEpisode, MemoryError, MemoryId, MemoryRecord, RecallBundle,
    RecallQuery,
};

#[async_trait]
pub trait MemoryService: Send + Sync {
    async fn remember(&self, record: MemoryRecord) -> Result<MemoryRecord, MemoryError>;

    async fn remember_batch(
        &self,
        records: Vec<MemoryRecord>,
    ) -> Result<Vec<MemoryRecord>, MemoryError>;

    async fn recall(&self, query: RecallQuery) -> Result<RecallBundle, MemoryError>;

    async fn get(&self, id: &MemoryId) -> Result<Option<MemoryRecord>, MemoryError>;

    async fn list_active(
        &self,
        scopes: &[crate::MemoryScope],
    ) -> Result<Vec<MemoryRecord>, MemoryError>;

    async fn forget(&self, id: &MemoryId, reason: &str) -> Result<(), MemoryError>;

    async fn append_episode(&self, episode: MemoryEpisode) -> Result<(), MemoryError>;

    async fn search_episodes(
        &self,
        query: EpisodeQuery,
    ) -> Result<Vec<MemoryEpisode>, MemoryError>;
}

#[async_trait]
pub trait MemoryExtractor: Send + Sync {
    async fn extract(
        &self,
        episode: &MemoryEpisode,
    ) -> Result<Vec<MemoryCandidate>, MemoryError>;
}

#[async_trait]
pub trait MemoryProjection: Send + Sync {
    async fn refresh(&self, records: &[MemoryRecord]) -> Result<(), MemoryError>;
}
