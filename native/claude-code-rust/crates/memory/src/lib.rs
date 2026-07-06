//! Local-first, provider-independent long-term memory contracts and adapters.

mod model;
mod ports;

pub use model::{
    EpisodeQuery, MemoryCandidate, MemoryError, MemoryEpisode, MemoryId, MemoryKind, MemoryRecord,
    MemoryRecordBuilder, MemoryScope, MemoryScopeKind, MemoryStatus, RecallBundle, RecallEvidence,
    RecallQuery,
};
pub use ports::{MemoryExtractor, MemoryProjection, MemoryService};
