use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use agent_protocol::{AgentError, SessionId, StoreError};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::migration::ensure_v2;
use crate::{SessionEvent, SessionStore, TranscriptEnvelope, SESSION_SCHEMA_VERSION};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionManifest {
    pub schema_version: u32,
    pub session_id: String,
}

pub struct FileSessionStore {
    root: PathBuf,
    write_lock: Mutex<()>,
}

impl FileSessionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            write_lock: Mutex::new(()),
        }
    }

    pub fn session_dir(&self, session_id: &SessionId) -> Result<PathBuf, AgentError> {
        validate_session_id(session_id.as_str())?;
        Ok(self.root.join(session_id.as_str()))
    }

    fn load_envelopes(
        &self,
        session_id: &SessionId,
    ) -> Result<Vec<TranscriptEnvelope>, AgentError> {
        let directory = self.session_dir(session_id)?;
        ensure_v2(&directory, session_id.as_str())?;
        let content =
            std::fs::read_to_string(directory.join("transcript.jsonl")).map_err(io_error)?;
        content
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let envelope: TranscriptEnvelope =
                    serde_json::from_str(line).map_err(json_error)?;
                if envelope.schema_version != SESSION_SCHEMA_VERSION {
                    return Err(store_error(
                        "invalid_transcript_version",
                        envelope.schema_version.to_string(),
                    ));
                }
                Ok(envelope)
            })
            .collect()
    }
}

#[async_trait]
impl SessionStore for FileSessionStore {
    async fn events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, AgentError> {
        Ok(self
            .load_envelopes(session_id)?
            .into_iter()
            .map(|envelope| envelope.event)
            .collect())
    }

    async fn append(&self, session_id: &SessionId, event: SessionEvent) -> Result<(), AgentError> {
        let _guard = self.write_lock.lock().await;
        let directory = self.session_dir(session_id)?;
        ensure_v2(&directory, session_id.as_str())?;
        let sequence = self.load_envelopes(session_id)?.len() as u64;
        let envelope = TranscriptEnvelope {
            schema_version: SESSION_SCHEMA_VERSION,
            sequence,
            event,
        };
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("transcript.jsonl"))
            .map_err(io_error)?;
        serde_json::to_writer(&mut file, &envelope).map_err(json_error)?;
        file.write_all(b"\n").map_err(io_error)?;
        file.sync_data().map_err(io_error)
    }
}

fn validate_session_id(value: &str) -> Result<(), AgentError> {
    if value.is_empty()
        || !value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return Err(store_error("invalid_session_id", value));
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> AgentError {
    store_error("session_io", error.to_string())
}
fn json_error(error: serde_json::Error) -> AgentError {
    store_error("session_json", error.to_string())
}
fn store_error(code: impl Into<String>, message: impl Into<String>) -> AgentError {
    StoreError::new(code, message).into()
}
