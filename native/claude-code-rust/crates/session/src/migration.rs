use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use agent_protocol::{AgentError, StoreError};
use serde::Deserialize;

use crate::{SessionEvent, SessionManifest, TranscriptEnvelope, SESSION_SCHEMA_VERSION};

const MANIFEST: &str = "manifest.json";
const TRANSCRIPT: &str = "transcript.jsonl";
const LOCK: &str = ".session-migration.lock";

pub fn ensure_v2(session_dir: &Path, expected_session_id: &str) -> Result<(), AgentError> {
    fs::create_dir_all(session_dir).map_err(io_error)?;
    let manifest = session_dir.join(MANIFEST);
    let transcript = session_dir.join(TRANSCRIPT);
    if !manifest.exists() {
        create_v2(&manifest, &transcript, expected_session_id)?;
        return Ok(());
    }

    let manifest_value: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).map_err(io_error)?).map_err(json_error)?;
    let manifest_version = manifest_value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1) as u32;
    if manifest_version > SESSION_SCHEMA_VERSION {
        return Err(store_error("unsupported_session_version", format!("session schema {manifest_version} is newer than supported schema {SESSION_SCHEMA_VERSION}")));
    }
    let transcript_version = inspect_transcript_version(&transcript)?;
    if manifest_version == SESSION_SCHEMA_VERSION && transcript_version == SESSION_SCHEMA_VERSION {
        return Ok(());
    }
    migrate_v1(
        session_dir,
        expected_session_id,
        manifest_version,
        transcript_version,
    )
}

fn create_v2(manifest: &Path, transcript: &Path, session_id: &str) -> Result<(), AgentError> {
    write_synced(
        manifest,
        &serde_json::to_vec_pretty(&SessionManifest {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: session_id.to_string(),
        })
        .map_err(json_error)?,
    )?;
    write_synced(transcript, b"")
}

fn migrate_v1(
    session_dir: &Path,
    session_id: &str,
    manifest_version: u32,
    transcript_version: u32,
) -> Result<(), AgentError> {
    if !matches!(manifest_version, 1 | SESSION_SCHEMA_VERSION)
        || !matches!(transcript_version, 1 | SESSION_SCHEMA_VERSION)
    {
        return Err(store_error(
            "unsupported_session_version",
            "only v1 to v2 migration is supported",
        ));
    }
    let lock_path = session_dir.join(LOCK);
    recover_interrupted_lock(session_dir, &lock_path)?;
    let mut lock = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|error| store_error("session_migration_locked", error.to_string()))?;
    write!(lock, "{}", std::process::id()).map_err(io_error)?;
    lock.sync_all().map_err(io_error)?;
    let result = migrate_locked(
        session_dir,
        session_id,
        manifest_version,
        transcript_version,
    );
    let _ = fs::remove_file(&lock_path);
    result
}

fn migrate_locked(
    session_dir: &Path,
    session_id: &str,
    manifest_version: u32,
    transcript_version: u32,
) -> Result<(), AgentError> {
    let manifest = session_dir.join(MANIFEST);
    let transcript = session_dir.join(TRANSCRIPT);
    let envelopes = read_v1_events(&transcript, transcript_version)?;

    let manifest_temp = session_dir.join("manifest.json.v2.tmp");
    let transcript_temp = session_dir.join("transcript.jsonl.v2.tmp");
    if manifest_version == 1 {
        write_synced(
            &manifest_temp,
            &serde_json::to_vec_pretty(&SessionManifest {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: session_id.to_string(),
            })
            .map_err(json_error)?,
        )?;
    }
    if transcript_version == 1 {
        let mut bytes = Vec::new();
        for envelope in envelopes {
            serde_json::to_writer(&mut bytes, &envelope).map_err(json_error)?;
            bytes.push(b'\n');
        }
        write_synced(&transcript_temp, &bytes)?;
    }

    if manifest_version == 1 {
        replace_with_backup(&manifest, &manifest_temp)?;
    }
    if transcript_version == 1 {
        replace_with_backup(&transcript, &transcript_temp)?;
    }
    Ok(())
}

fn read_v1_events(path: &Path, version: u32) -> Result<Vec<TranscriptEnvelope>, AgentError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path).map_err(io_error)?;
    let mut events = Vec::new();
    for (index, line) in content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        if version == SESSION_SCHEMA_VERSION {
            let envelope: TranscriptEnvelope = serde_json::from_str(line).map_err(json_error)?;
            events.push(envelope);
        } else {
            let envelope: V1Envelope = serde_json::from_str(line).map_err(|error| {
                store_error(
                    "session_migration_invalid_event",
                    format!("line {}: {error}", index + 1),
                )
            })?;
            events.push(TranscriptEnvelope {
                schema_version: SESSION_SCHEMA_VERSION,
                sequence: envelope.sequence.unwrap_or(index as u64),
                event: envelope.event,
            });
        }
    }
    Ok(events)
}

fn inspect_transcript_version(path: &Path) -> Result<u32, AgentError> {
    if !path.exists() {
        return Ok(1);
    }
    let content = fs::read_to_string(path).map_err(io_error)?;
    let Some(line) = content.lines().find(|line| !line.trim().is_empty()) else {
        return Ok(1);
    };
    let value: serde_json::Value = serde_json::from_str(line).map_err(json_error)?;
    Ok(value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1) as u32)
}

fn recover_interrupted_lock(session_dir: &Path, lock_path: &Path) -> Result<(), AgentError> {
    if !lock_path.exists() {
        return Ok(());
    }
    let owner = fs::read_to_string(lock_path).unwrap_or_default();
    let has_temp = ["manifest.json.v2.tmp", "transcript.jsonl.v2.tmp"]
        .iter()
        .any(|name| session_dir.join(name).exists());
    if owner.trim() == std::process::id().to_string() || has_temp {
        for name in ["manifest.json.v2.tmp", "transcript.jsonl.v2.tmp"] {
            let _ = fs::remove_file(session_dir.join(name));
        }
        fs::remove_file(lock_path).map_err(io_error)?;
        Ok(())
    } else {
        Err(store_error(
            "session_migration_locked",
            "another process owns the migration lock",
        ))
    }
}

fn replace_with_backup(original: &Path, temporary: &Path) -> Result<(), AgentError> {
    let backup = backup_path(original);
    if original.exists() {
        if !backup.exists() {
            fs::rename(original, &backup).map_err(io_error)?;
        } else {
            fs::remove_file(original).map_err(io_error)?;
        }
    }
    fs::rename(temporary, original).map_err(io_error)
}

fn backup_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.v1.bak", path.display()))
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), AgentError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.sync_all().map_err(io_error)
}

#[derive(Deserialize)]
struct V1Envelope {
    #[serde(default)]
    sequence: Option<u64>,
    event: SessionEvent,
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
