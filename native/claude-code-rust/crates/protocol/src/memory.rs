use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEvidence {
    pub id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
    pub score: f32,
    pub confidence: f32,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub recorded_at: DateTime<Utc>,
    #[serde(default)]
    pub sources: Vec<String>,
}

impl MemoryEvidence {
    pub fn new(
        id: impl Into<String>,
        scope: impl Into<String>,
        kind: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            scope: scope.into(),
            kind: kind.into(),
            content: content.into(),
            score: 0.0,
            confidence: 1.0,
            valid_from: None,
            valid_to: None,
            recorded_at: Utc::now(),
            sources: Vec::new(),
        }
    }

    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.sources.push(source.into());
        self
    }
}
