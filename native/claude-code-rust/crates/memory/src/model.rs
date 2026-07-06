use std::fmt;

use agent_protocol::MemoryEvidence;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const DEFAULT_RECALL_LIMIT: usize = 8;
const MAX_RECALL_LIMIT: usize = 20;
const DEFAULT_TOKEN_BUDGET: usize = 4_000;
const DEFAULT_MIN_SCORE: f32 = 0.35;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MemoryId(String);

impl MemoryId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn generated() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MemoryId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScopeKind {
    User,
    Project,
    Agent,
    Team,
}

impl MemoryScopeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Agent => "agent",
            Self::Team => "team",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemoryScope {
    pub kind: MemoryScopeKind,
    pub key: String,
}

impl MemoryScope {
    pub fn new(kind: MemoryScopeKind, key: impl Into<String>) -> Self {
        Self {
            kind,
            key: key.into(),
        }
    }

    pub fn user(key: impl Into<String>) -> Self {
        Self::new(MemoryScopeKind::User, key)
    }

    pub fn project(key: impl Into<String>) -> Self {
        Self::new(MemoryScopeKind::Project, key)
    }

    pub fn agent(key: impl Into<String>) -> Self {
        Self::new(MemoryScopeKind::Agent, key)
    }

    pub fn team(key: impl Into<String>) -> Self {
        Self::new(MemoryScopeKind::Team, key)
    }

    pub fn label(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Fact,
    Preference,
    Procedure,
    Gotcha,
    Core,
}

impl MemoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Preference => "preference",
            Self::Procedure => "procedure",
            Self::Gotcha => "gotcha",
            Self::Core => "core",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    Active,
    Superseded,
    Forgotten,
}

impl MemoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Superseded => "superseded",
            Self::Forgotten => "forgotten",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: MemoryId,
    pub scope: MemoryScope,
    pub kind: MemoryKind,
    pub content: String,
    pub tags: Vec<String>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub recorded_at: DateTime<Utc>,
    pub confidence: f32,
    pub importance: f32,
    pub sources: Vec<String>,
    pub supersedes: Vec<MemoryId>,
    pub embedding: Option<Vec<f32>>,
    pub status: MemoryStatus,
}

impl MemoryRecord {
    pub fn builder(
        scope: MemoryScope,
        kind: MemoryKind,
        content: impl Into<String>,
    ) -> MemoryRecordBuilder {
        MemoryRecordBuilder::new(scope, kind, content.into())
    }

    pub fn validate(&self) -> Result<(), MemoryError> {
        validate_content(&self.content)?;
        validate_unit_interval("confidence", self.confidence)?;
        validate_unit_interval("importance", self.importance)?;
        if self.scope.key.trim().is_empty() {
            return Err(MemoryError::Invalid("memory scope key is empty".into()));
        }
        if let (Some(from), Some(to)) = (self.valid_from, self.valid_to) {
            if to <= from {
                return Err(MemoryError::Invalid(
                    "valid_to must be later than valid_from".into(),
                ));
            }
        }
        if let Some(embedding) = &self.embedding {
            if embedding.is_empty() || embedding.iter().any(|value| !value.is_finite()) {
                return Err(MemoryError::Invalid(
                    "embedding must contain finite values".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn as_evidence(&self, score: f32) -> MemoryEvidence {
        MemoryEvidence {
            id: self.id.to_string(),
            scope: self.scope.label(),
            kind: self.kind.as_str().to_string(),
            content: self.content.clone(),
            score,
            confidence: self.confidence,
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            recorded_at: self.recorded_at,
            sources: self.sources.clone(),
        }
    }
}

pub struct MemoryRecordBuilder {
    record: MemoryRecord,
}

impl MemoryRecordBuilder {
    fn new(scope: MemoryScope, kind: MemoryKind, content: String) -> Self {
        Self {
            record: MemoryRecord {
                id: MemoryId::generated(),
                scope,
                kind,
                content,
                tags: Vec::new(),
                valid_from: None,
                valid_to: None,
                recorded_at: Utc::now(),
                confidence: 0.8,
                importance: 0.5,
                sources: Vec::new(),
                supersedes: Vec::new(),
                embedding: None,
                status: MemoryStatus::Active,
            },
        }
    }

    pub fn id(mut self, id: MemoryId) -> Self {
        self.record.id = id;
        self
    }

    pub fn confidence(mut self, value: f32) -> Self {
        self.record.confidence = value;
        self
    }

    pub fn importance(mut self, value: f32) -> Self {
        self.record.importance = value;
        self
    }

    pub fn tag(mut self, value: impl Into<String>) -> Self {
        self.record.tags.push(value.into());
        self
    }

    pub fn source(mut self, value: impl Into<String>) -> Self {
        self.record.sources.push(value.into());
        self
    }

    pub fn supersedes(mut self, value: MemoryId) -> Self {
        self.record.supersedes.push(value);
        self
    }

    pub fn valid_from(mut self, value: DateTime<Utc>) -> Self {
        self.record.valid_from = Some(value);
        self
    }

    pub fn valid_to(mut self, value: DateTime<Utc>) -> Self {
        self.record.valid_to = Some(value);
        self
    }

    pub fn recorded_at(mut self, value: DateTime<Utc>) -> Self {
        self.record.recorded_at = value;
        self
    }

    pub fn embedding(mut self, value: Vec<f32>) -> Self {
        self.record.embedding = Some(value);
        self
    }

    pub fn build(self) -> Result<MemoryRecord, MemoryError> {
        self.record.validate()?;
        Ok(self.record)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEpisode {
    pub id: String,
    pub scope: MemoryScope,
    pub session_id: String,
    pub occurred_at: DateTime<Utc>,
    pub payload: String,
    pub sources: Vec<String>,
}

impl MemoryEpisode {
    pub fn new(
        scope: MemoryScope,
        session_id: impl Into<String>,
        payload: impl Into<String>,
    ) -> Result<Self, MemoryError> {
        let payload = payload.into();
        validate_content(&payload)?;
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            scope,
            session_id: session_id.into(),
            occurred_at: Utc::now(),
            payload,
            sources: Vec::new(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct RecallQuery {
    pub text: String,
    pub scopes: Vec<MemoryScope>,
    pub kinds: Vec<MemoryKind>,
    pub subqueries: Vec<String>,
    pub query_embedding: Option<Vec<f32>>,
    pub as_of: DateTime<Utc>,
    pub limit: usize,
    pub token_budget: usize,
    pub min_score: f32,
}

impl RecallQuery {
    pub fn new(text: impl Into<String>, scopes: Vec<MemoryScope>) -> Result<Self, MemoryError> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(MemoryError::Invalid("recall query is empty".into()));
        }
        if scopes.is_empty() || scopes.iter().any(|scope| scope.key.trim().is_empty()) {
            return Err(MemoryError::Invalid(
                "at least one non-empty memory scope is required".into(),
            ));
        }
        Ok(Self {
            text,
            scopes,
            kinds: Vec::new(),
            subqueries: Vec::new(),
            query_embedding: None,
            as_of: Utc::now(),
            limit: DEFAULT_RECALL_LIMIT,
            token_budget: DEFAULT_TOKEN_BUDGET,
            min_score: DEFAULT_MIN_SCORE,
        })
    }

    pub fn with_limit(mut self, value: usize) -> Self {
        self.limit = value.clamp(1, MAX_RECALL_LIMIT);
        self
    }

    pub fn with_token_budget(mut self, value: usize) -> Self {
        self.token_budget = value.max(1);
        self
    }

    pub fn with_min_score(mut self, value: f32) -> Self {
        self.min_score = value.clamp(0.0, 1.0);
        self
    }

    pub fn with_embedding(mut self, value: Vec<f32>) -> Self {
        self.query_embedding = Some(value);
        self
    }

    pub fn with_kind(mut self, value: MemoryKind) -> Self {
        self.kinds.push(value);
        self
    }

    pub fn with_subquery(mut self, value: impl Into<String>) -> Self {
        self.subqueries.push(value.into());
        self
    }

    pub fn as_of(mut self, value: DateTime<Utc>) -> Self {
        self.as_of = value;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecallEvidence {
    pub record: MemoryRecord,
    pub score: f32,
}

impl RecallEvidence {
    pub fn into_protocol(self) -> MemoryEvidence {
        self.record.as_evidence(self.score)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecallBundle {
    pub evidence: Vec<RecallEvidence>,
    pub estimated_tokens: usize,
    pub rejected_candidates: usize,
}

#[derive(Debug, Clone)]
pub struct EpisodeQuery {
    pub text: String,
    pub scopes: Vec<MemoryScope>,
    pub limit: usize,
}

impl EpisodeQuery {
    pub fn new(text: impl Into<String>, scopes: Vec<MemoryScope>) -> Result<Self, MemoryError> {
        let recall = RecallQuery::new(text, scopes)?;
        Ok(Self {
            text: recall.text,
            scopes: recall.scopes,
            limit: recall.limit,
        })
    }
}

#[derive(Debug, Clone)]
pub struct MemoryCandidate {
    pub scope: MemoryScope,
    pub kind: MemoryKind,
    pub content: String,
    pub confidence: f32,
    pub importance: f32,
    pub sources: Vec<String>,
    pub supersedes: Vec<MemoryId>,
}

impl MemoryCandidate {
    pub fn into_record(self) -> Result<MemoryRecord, MemoryError> {
        let mut builder = MemoryRecord::builder(self.scope, self.kind, self.content)
            .confidence(self.confidence)
            .importance(self.importance);
        for source in self.sources {
            builder = builder.source(source);
        }
        for id in self.supersedes {
            builder = builder.supersedes(id);
        }
        builder.build()
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MemoryError {
    #[error("invalid memory: {0}")]
    Invalid(String),
    #[error("memory storage failed: {0}")]
    Store(String),
    #[error("memory extraction failed: {0}")]
    Extraction(String),
    #[error("memory projection failed: {0}")]
    Projection(String),
}

fn validate_content(content: &str) -> Result<(), MemoryError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::Invalid("memory content is empty".into()));
    }
    let uppercase = trimmed.to_ascii_uppercase();
    let secret_markers = [
        "API_KEY=",
        "API KEY=",
        "ACCESS_TOKEN=",
        "AUTH_TOKEN=",
        "SECRET=",
        "BEGIN PRIVATE KEY",
    ];
    if secret_markers
        .iter()
        .any(|marker| uppercase.contains(marker))
    {
        return Err(MemoryError::Invalid(
            "memory content appears to contain a secret".into(),
        ));
    }
    Ok(())
}

fn validate_unit_interval(name: &str, value: f32) -> Result<(), MemoryError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(MemoryError::Invalid(format!(
            "{name} must be between 0 and 1"
        )));
    }
    Ok(())
}
