use std::sync::{Arc, Mutex};

use agent_memory::{
    EpisodeQuery, MemoryKind, MemoryRecord, MemoryScope, MemoryService, SqliteMemoryStore,
};
use agent_protocol::{
    AgentError, AgentRunner, Cancellation, Message, MessageRole, QueryCommand, QueryEvent,
    QueryEventSink, QueryOutcome, RunEventSink, RunId, RunOutcome, RunRequest, SessionId,
    TerminationReason, Usage,
};
use agent_session::{InMemorySessionStore, QueryService, RuntimeAssembler};
use async_trait::async_trait;

struct Active;
impl Cancellation for Active {
    fn is_cancelled(&self) -> bool {
        false
    }
}

struct Sink;
#[async_trait]
impl QueryEventSink for Sink {
    async fn emit(&self, _event: QueryEvent) {}
}

struct CapturingAssembler {
    captured: Arc<Mutex<Option<RunRequest>>>,
}

struct CapturingRunner {
    captured: Arc<Mutex<Option<RunRequest>>>,
}

#[async_trait]
impl RuntimeAssembler for CapturingAssembler {
    async fn create(
        &self,
        _command: &QueryCommand,
        _events: Arc<dyn RunEventSink>,
        _cancellation: Arc<dyn Cancellation>,
    ) -> Result<Box<dyn AgentRunner>, AgentError> {
        Ok(Box::new(CapturingRunner {
            captured: self.captured.clone(),
        }))
    }
}

#[async_trait]
impl AgentRunner for CapturingRunner {
    async fn run(&self, request: RunRequest) -> RunOutcome {
        *self.captured.lock().unwrap() = Some(request);
        RunOutcome::Completed {
            answer: "Use conventional commits".into(),
            reasoning: None,
            usage: Usage::default(),
            termination: TerminationReason::FinalAnswer,
        }
    }
}

#[tokio::test]
async fn session_recalls_project_memory_and_appends_a_terminal_episode() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().canonicalize().unwrap();
    let memory = Arc::new(SqliteMemoryStore::open(root.path().join("memory.db")).unwrap());
    memory
        .remember(
            MemoryRecord::builder(
                MemoryScope::project(workspace.to_string_lossy()),
                MemoryKind::Procedure,
                "Use conventional commits for commit messages",
            )
            .confidence(1.0)
            .importance(1.0)
            .source("user:earlier-turn")
            .build()
            .unwrap(),
        )
        .await
        .unwrap();

    let captured = Arc::new(Mutex::new(None));
    let service = QueryService::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(CapturingAssembler {
            captured: captured.clone(),
        }),
    )
    .with_memory(memory.clone());
    let command = QueryCommand {
        session_id: SessionId::new("session"),
        run_id: RunId::new("run"),
        input: Message::new(MessageRole::User, "Which commit messages should I use?"),
        model: "fake".into(),
        workspace_root: workspace.clone(),
        max_iterations: 4,
    };

    let outcome = service
        .submit(command, Arc::new(Sink), Arc::new(Active))
        .await;
    assert!(matches!(outcome, QueryOutcome::Completed { .. }));
    let request = captured.lock().unwrap().clone().unwrap();
    assert_eq!(request.memory.len(), 1);
    assert!(request.memory[0].content.contains("conventional commits"));

    let episodes = memory
        .search_episodes(
            EpisodeQuery::new(
                "conventional commits",
                vec![MemoryScope::project(workspace.to_string_lossy())],
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(episodes.len(), 1);
    assert!(episodes[0].payload.contains("Which commit messages"));
    assert!(episodes[0].payload.contains("Use conventional commits"));
}
