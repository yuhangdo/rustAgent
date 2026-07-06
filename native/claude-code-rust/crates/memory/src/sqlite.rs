use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};

use crate::{
    EpisodeQuery, MemoryEpisode, MemoryError, MemoryId, MemoryKind, MemoryRecord, MemoryScope,
    MemoryScopeKind, MemoryService, MemoryStatus, RecallBundle, RecallQuery,
};

const SCHEMA_VERSION: i64 = 1;
const SEARCH_CANDIDATE_LIMIT: i64 = 100;

pub struct SqliteMemoryStore {
    connection: Mutex<Connection>,
}

impl SqliteMemoryStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MemoryError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(store_error)?;
        }
        let connection = Connection::open(path).map_err(store_error)?;
        initialize(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn open_in_memory() -> Result<Self, MemoryError> {
        let connection = Connection::open_in_memory().map_err(store_error)?;
        initialize(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>, MemoryError> {
        self.connection
            .lock()
            .map_err(|_| MemoryError::Store("memory database lock was poisoned".into()))
    }
}

#[async_trait]
impl MemoryService for SqliteMemoryStore {
    async fn remember(&self, record: MemoryRecord) -> Result<MemoryRecord, MemoryError> {
        let mut records = self.remember_batch(vec![record]).await?;
        records
            .pop()
            .ok_or_else(|| MemoryError::Store("memory insert returned no record".into()))
    }

    async fn remember_batch(
        &self,
        records: Vec<MemoryRecord>,
    ) -> Result<Vec<MemoryRecord>, MemoryError> {
        let records = records.into_iter().map(normalize_times).collect::<Vec<_>>();
        for record in &records {
            record.validate()?;
        }
        let mut connection = self.connection()?;
        let transaction = connection.transaction().map_err(store_error)?;
        for record in &records {
            insert_record(&transaction, record)?;
        }
        transaction.commit().map_err(store_error)?;
        Ok(records)
    }

    async fn recall(&self, query: RecallQuery) -> Result<RecallBundle, MemoryError> {
        let connection = self.connection()?;
        crate::recall::recall(&connection, query)
    }

    async fn get(&self, id: &MemoryId) -> Result<Option<MemoryRecord>, MemoryError> {
        let connection = self.connection()?;
        get_record(&connection, id)
    }

    async fn list_active(&self, scopes: &[MemoryScope]) -> Result<Vec<MemoryRecord>, MemoryError> {
        if scopes.is_empty() {
            return Err(MemoryError::Invalid(
                "at least one memory scope is required".into(),
            ));
        }
        let scope_set = scopes.iter().cloned().collect::<HashSet<_>>();
        let connection = self.connection()?;
        let mut records = all_records(&connection)?
            .into_iter()
            .filter(|record| {
                record.status == MemoryStatus::Active && scope_set.contains(&record.scope)
            })
            .collect::<Vec<_>>();
        records.sort_by(|left, right| {
            left.recorded_at
                .cmp(&right.recorded_at)
                .then_with(|| left.id.as_str().cmp(right.id.as_str()))
        });
        Ok(records)
    }

    async fn forget(&self, id: &MemoryId, reason: &str) -> Result<(), MemoryError> {
        if reason.trim().is_empty() {
            return Err(MemoryError::Invalid("forget reason is empty".into()));
        }
        let mut connection = self.connection()?;
        let transaction = connection.transaction().map_err(store_error)?;
        let updated = transaction
            .execute(
                "UPDATE memory_records
                 SET status = 'forgotten', valid_to = COALESCE(valid_to, ?2), forgotten_reason = ?3
                 WHERE id = ?1",
                params![id.as_str(), to_millis(Utc::now()), reason],
            )
            .map_err(store_error)?;
        if updated == 0 {
            return Err(MemoryError::Store(format!("memory {id} was not found")));
        }
        transaction
            .execute("DELETE FROM memory_fts WHERE id = ?1", params![id.as_str()])
            .map_err(store_error)?;
        transaction.commit().map_err(store_error)
    }

    async fn append_episode(&self, episode: MemoryEpisode) -> Result<(), MemoryError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction().map_err(store_error)?;
        transaction
            .execute(
                "INSERT INTO memory_episodes
                 (id, scope_kind, scope_key, session_id, occurred_at, payload, sources)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    episode.id,
                    episode.scope.kind.as_str(),
                    episode.scope.key,
                    episode.session_id,
                    to_millis(episode.occurred_at),
                    episode.payload,
                    json(&episode.sources)?,
                ],
            )
            .map_err(store_error)?;
        transaction
            .execute(
                "INSERT INTO episode_fts (id, payload) VALUES (?1, ?2)",
                params![episode.id, episode.payload],
            )
            .map_err(store_error)?;
        transaction.commit().map_err(store_error)
    }

    async fn search_episodes(
        &self,
        query: EpisodeQuery,
    ) -> Result<Vec<MemoryEpisode>, MemoryError> {
        let connection = self.connection()?;
        let scope_set = query.scopes.into_iter().collect::<HashSet<_>>();
        let mut episodes = Vec::new();
        for (_, id) in search_fts(&connection, "episode_fts", "payload", &query.text)? {
            let episode = connection
                .query_row(
                    "SELECT id, scope_kind, scope_key, session_id, occurred_at, payload, sources
                     FROM memory_episodes WHERE id = ?1",
                    params![id],
                    row_to_episode,
                )
                .optional()
                .map_err(store_error)?;
            if let Some(episode) = episode.filter(|item| scope_set.contains(&item.scope)) {
                episodes.push(episode);
                if episodes.len() >= query.limit {
                    break;
                }
            }
        }
        Ok(episodes)
    }
}

fn initialize(connection: &Connection) -> Result<(), MemoryError> {
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS memory_schema (
                 version INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS memory_records (
                 id TEXT PRIMARY KEY,
                 scope_kind TEXT NOT NULL,
                 scope_key TEXT NOT NULL,
                 kind TEXT NOT NULL,
                 content TEXT NOT NULL,
                 tags TEXT NOT NULL,
                 valid_from INTEGER,
                 valid_to INTEGER,
                 recorded_at INTEGER NOT NULL,
                 confidence REAL NOT NULL,
                 importance REAL NOT NULL,
                 sources TEXT NOT NULL,
                 supersedes TEXT NOT NULL,
                 embedding TEXT,
                 status TEXT NOT NULL,
                 forgotten_reason TEXT
             );
             CREATE INDEX IF NOT EXISTS memory_scope_status_idx
                 ON memory_records(scope_kind, scope_key, status);
             CREATE INDEX IF NOT EXISTS memory_validity_idx
                 ON memory_records(valid_from, valid_to);
             CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(
                 id UNINDEXED, content, tags, tokenize='unicode61'
             );
             CREATE TABLE IF NOT EXISTS memory_episodes (
                 id TEXT PRIMARY KEY,
                 scope_kind TEXT NOT NULL,
                 scope_key TEXT NOT NULL,
                 session_id TEXT NOT NULL,
                 occurred_at INTEGER NOT NULL,
                 payload TEXT NOT NULL,
                 sources TEXT NOT NULL
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS episode_fts USING fts5(
                 id UNINDEXED, payload, tokenize='unicode61'
             );",
        )
        .map_err(store_error)?;
    let version = connection
        .query_row("SELECT version FROM memory_schema LIMIT 1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(store_error)?;
    match version {
        None => connection
            .execute(
                "INSERT INTO memory_schema(version) VALUES (?1)",
                params![SCHEMA_VERSION],
            )
            .map(|_| ())
            .map_err(store_error),
        Some(SCHEMA_VERSION) => Ok(()),
        Some(other) => Err(MemoryError::Store(format!(
            "unsupported memory schema version {other}"
        ))),
    }
}

fn insert_record(transaction: &Transaction<'_>, record: &MemoryRecord) -> Result<(), MemoryError> {
    let close_at = record.valid_from.unwrap_or(record.recorded_at);
    for superseded in &record.supersedes {
        let existing_scope = transaction
            .query_row(
                "SELECT scope_kind, scope_key FROM memory_records WHERE id = ?1",
                params![superseded.as_str()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(store_error)?
            .ok_or_else(|| {
                MemoryError::Store(format!("superseded memory {superseded} not found"))
            })?;
        if existing_scope
            != (
                record.scope.kind.as_str().to_string(),
                record.scope.key.clone(),
            )
        {
            return Err(MemoryError::Invalid(
                "a memory cannot supersede a record in another scope".into(),
            ));
        }
        transaction
            .execute(
                "UPDATE memory_records SET status = 'superseded', valid_to = ?2 WHERE id = ?1",
                params![superseded.as_str(), to_millis(close_at)],
            )
            .map_err(store_error)?;
    }

    transaction
        .execute(
            "INSERT INTO memory_records
             (id, scope_kind, scope_key, kind, content, tags, valid_from, valid_to,
              recorded_at, confidence, importance, sources, supersedes, embedding, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                record.id.as_str(),
                record.scope.kind.as_str(),
                record.scope.key,
                record.kind.as_str(),
                record.content,
                json(&record.tags)?,
                record.valid_from.map(to_millis),
                record.valid_to.map(to_millis),
                to_millis(record.recorded_at),
                record.confidence,
                record.importance,
                json(&record.sources)?,
                json(&record.supersedes)?,
                record.embedding.as_ref().map(json).transpose()?,
                record.status.as_str(),
            ],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "INSERT INTO memory_fts (id, content, tags) VALUES (?1, ?2, ?3)",
            params![record.id.as_str(), record.content, record.tags.join(" ")],
        )
        .map_err(store_error)?;
    Ok(())
}

pub(crate) fn get_record(
    connection: &Connection,
    id: &MemoryId,
) -> Result<Option<MemoryRecord>, MemoryError> {
    connection
        .query_row(
            "SELECT id, scope_kind, scope_key, kind, content, tags, valid_from, valid_to,
                    recorded_at, confidence, importance, sources, supersedes, embedding, status
             FROM memory_records WHERE id = ?1",
            params![id.as_str()],
            row_to_record,
        )
        .optional()
        .map_err(store_error)
}

fn row_to_record(row: &Row<'_>) -> rusqlite::Result<MemoryRecord> {
    let embedding: Option<String> = row.get(13)?;
    Ok(MemoryRecord {
        id: MemoryId::new(row.get::<_, String>(0)?),
        scope: MemoryScope::new(
            parse_scope_kind(&row.get::<_, String>(1)?),
            row.get::<_, String>(2)?,
        ),
        kind: parse_kind(&row.get::<_, String>(3)?),
        content: row.get(4)?,
        tags: from_json(&row.get::<_, String>(5)?),
        valid_from: row.get::<_, Option<i64>>(6)?.and_then(from_millis),
        valid_to: row.get::<_, Option<i64>>(7)?.and_then(from_millis),
        recorded_at: from_millis(row.get(8)?).unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
        confidence: row.get(9)?,
        importance: row.get(10)?,
        sources: from_json(&row.get::<_, String>(11)?),
        supersedes: from_json(&row.get::<_, String>(12)?),
        embedding: embedding.map(|value| from_json(&value)),
        status: parse_status(&row.get::<_, String>(14)?),
    })
}

fn row_to_episode(row: &Row<'_>) -> rusqlite::Result<MemoryEpisode> {
    Ok(MemoryEpisode {
        id: row.get(0)?,
        scope: MemoryScope::new(
            parse_scope_kind(&row.get::<_, String>(1)?),
            row.get::<_, String>(2)?,
        ),
        session_id: row.get(3)?,
        occurred_at: from_millis(row.get(4)?).unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
        payload: row.get(5)?,
        sources: from_json(&row.get::<_, String>(6)?),
    })
}

pub(crate) fn all_records(connection: &Connection) -> Result<Vec<MemoryRecord>, MemoryError> {
    let mut statement = connection
        .prepare(
            "SELECT id, scope_kind, scope_key, kind, content, tags, valid_from, valid_to,
                    recorded_at, confidence, importance, sources, supersedes, embedding, status
             FROM memory_records",
        )
        .map_err(store_error)?;
    let rows = statement
        .query_map([], row_to_record)
        .map_err(store_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(store_error)
}

pub(crate) fn search_fts(
    connection: &Connection,
    table: &str,
    rank_column: &str,
    text: &str,
) -> Result<Vec<(f64, String)>, MemoryError> {
    let Some(query) = fts_query(text) else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "SELECT bm25({table}), id FROM {table} WHERE {rank_column} MATCH ?1
         ORDER BY bm25({table}) LIMIT ?2"
    );
    let mut statement = connection.prepare(&sql).map_err(store_error)?;
    let rows = statement
        .query_map(params![query, SEARCH_CANDIDATE_LIMIT], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(store_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(store_error)
}

fn fts_query(text: &str) -> Option<String> {
    let mut terms = text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();
    terms.sort();
    terms.dedup();
    (!terms.is_empty()).then(|| terms.join(" OR "))
}

pub(crate) fn record_matches_query(record: &MemoryRecord, query: &RecallQuery) -> bool {
    let in_scope = query.scopes.iter().any(|scope| scope == &record.scope);
    let kind_matches = query.kinds.is_empty() || query.kinds.contains(&record.kind);
    let status_matches = record.status != MemoryStatus::Forgotten;
    let started = record.valid_from.is_none_or(|from| from <= query.as_of);
    let not_ended = record.valid_to.is_none_or(|to| query.as_of < to);
    in_scope && kind_matches && status_matches && started && not_ended
}

fn parse_scope_kind(value: &str) -> MemoryScopeKind {
    match value {
        "user" => MemoryScopeKind::User,
        "agent" => MemoryScopeKind::Agent,
        "team" => MemoryScopeKind::Team,
        _ => MemoryScopeKind::Project,
    }
}

fn parse_kind(value: &str) -> MemoryKind {
    match value {
        "preference" => MemoryKind::Preference,
        "procedure" => MemoryKind::Procedure,
        "gotcha" => MemoryKind::Gotcha,
        "core" => MemoryKind::Core,
        _ => MemoryKind::Fact,
    }
}

fn parse_status(value: &str) -> MemoryStatus {
    match value {
        "superseded" => MemoryStatus::Superseded,
        "forgotten" => MemoryStatus::Forgotten,
        _ => MemoryStatus::Active,
    }
}

fn to_millis(value: DateTime<Utc>) -> i64 {
    value.timestamp_millis()
}

fn normalize_times(mut record: MemoryRecord) -> MemoryRecord {
    record.recorded_at = from_millis(to_millis(record.recorded_at)).unwrap_or(record.recorded_at);
    record.valid_from = record
        .valid_from
        .and_then(|value| from_millis(to_millis(value)));
    record.valid_to = record
        .valid_to
        .and_then(|value| from_millis(to_millis(value)));
    record
}

fn from_millis(value: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(value)
}

fn json<T: serde::Serialize + ?Sized>(value: &T) -> Result<String, MemoryError> {
    serde_json::to_string(value).map_err(store_error)
}

fn from_json<T: serde::de::DeserializeOwned + Default>(value: &str) -> T {
    serde_json::from_str(value).unwrap_or_default()
}

fn store_error(error: impl std::fmt::Display) -> MemoryError {
    MemoryError::Store(error.to_string())
}
