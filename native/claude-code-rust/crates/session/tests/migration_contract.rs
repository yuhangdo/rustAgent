use agent_protocol::{Message, MessageRole, SessionId};
use agent_session::{FileSessionStore, SessionEvent, SessionStore, SESSION_SCHEMA_VERSION};
use serde_json::json;

fn write_v1(root: &std::path::Path, transcript_line: serde_json::Value) -> std::path::PathBuf {
    let directory = root.join("session");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.json"),
        r#"{"session_id":"session"}"#,
    )
    .unwrap();
    std::fs::write(
        directory.join("transcript.jsonl"),
        format!("{transcript_line}\n"),
    )
    .unwrap();
    directory
}

#[tokio::test]
async fn v1_is_backed_up_and_atomically_upgraded_to_v2() {
    let root = tempfile::tempdir().unwrap();
    let event = SessionEvent::UserMessage {
        message: Message::new(MessageRole::User, "hello"),
    };
    let directory = write_v1(root.path(), json!({"sequence": 0, "event": event}));
    let store = FileSessionStore::new(root.path());

    let events = store.events(&SessionId::new("session")).await.unwrap();

    assert_eq!(events, vec![event]);
    assert!(directory.join("manifest.json.v1.bak").exists());
    assert!(directory.join("transcript.jsonl.v1.bak").exists());
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["schema_version"], SESSION_SCHEMA_VERSION);
    let transcript = std::fs::read_to_string(directory.join("transcript.jsonl")).unwrap();
    assert!(transcript.contains(&format!("\"schema_version\":{SESSION_SCHEMA_VERSION}")));
}

#[tokio::test]
async fn unknown_events_abort_without_touching_v1_data() {
    let root = tempfile::tempdir().unwrap();
    let bad = json!({"sequence": 0, "event": {"type": "future_event", "data": {}}});
    let directory = write_v1(root.path(), bad);
    let original_manifest = std::fs::read(directory.join("manifest.json")).unwrap();
    let original_transcript = std::fs::read(directory.join("transcript.jsonl")).unwrap();
    let store = FileSessionStore::new(root.path());

    assert!(store.events(&SessionId::new("session")).await.is_err());
    assert_eq!(
        std::fs::read(directory.join("manifest.json")).unwrap(),
        original_manifest
    );
    assert_eq!(
        std::fs::read(directory.join("transcript.jsonl")).unwrap(),
        original_transcript
    );
    assert!(!directory.join("manifest.json.v1.bak").exists());
}

#[tokio::test]
async fn an_interrupted_same_process_migration_is_safe_to_retry() {
    let root = tempfile::tempdir().unwrap();
    let event = SessionEvent::UserMessage {
        message: Message::new(MessageRole::User, "hello"),
    };
    let directory = write_v1(root.path(), json!({"sequence": 0, "event": event}));
    std::fs::write(
        directory.join(".session-migration.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    std::fs::write(directory.join("manifest.json.v2.tmp"), "partial").unwrap();
    let store = FileSessionStore::new(root.path());

    assert_eq!(
        store.events(&SessionId::new("session")).await.unwrap(),
        vec![event]
    );
    assert!(!directory.join(".session-migration.lock").exists());
}
