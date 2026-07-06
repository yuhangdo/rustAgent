//! Local-first, provider-independent long-term memory contracts and adapters.

mod formation;
mod model;
mod ports;
mod projection;
mod recall;
mod sqlite;

pub use formation::{FormationReport, MemoryFormationService};
pub use model::{
    EpisodeQuery, MemoryCandidate, MemoryEpisode, MemoryError, MemoryId, MemoryKind, MemoryRecord,
    MemoryRecordBuilder, MemoryScope, MemoryScopeKind, MemoryStatus, RecallBundle, RecallEvidence,
    RecallQuery,
};
pub use ports::{MemoryExtractor, MemoryProjection, MemoryService};
pub use projection::MarkdownMemoryProjection;
pub use sqlite::SqliteMemoryStore;
