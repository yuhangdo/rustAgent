use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use agent_protocol::{
    AgentError, AgentRunner, ExternalRuntimeEvent, Message, MessageRole, RunId, RunOutcome,
    RunRequest, RuntimeFactory, RuntimeMailbox, SessionId,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::AgentDefinition;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    Foreground,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Running,
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LaunchResult {
    Completed(RunOutcome),
    Background { task_id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum SubagentEvent {
    Launched {
        task_id: String,
        agent: String,
        prompt: String,
    },
    Completed {
        task_id: String,
        outcome: RunOutcome,
    },
    Stopped {
        task_id: String,
    },
    Restarted {
        task_id: String,
    },
}

struct TaskRecord {
    definition: AgentDefinition,
    prompt: String,
    status: TaskStatus,
    handle: Option<JoinHandle<()>>,
    outcome: Option<RunOutcome>,
}

struct Inner {
    factory: Arc<dyn RuntimeFactory>,
    tasks: Mutex<HashMap<String, TaskRecord>>,
    mailbox: Mutex<VecDeque<ExternalRuntimeEvent>>,
    transcript: Mutex<Vec<SubagentEvent>>,
}

#[derive(Clone)]
pub struct SubagentManager {
    inner: Arc<Inner>,
}

impl SubagentManager {
    pub fn new(factory: Arc<dyn RuntimeFactory>) -> Self {
        Self {
            inner: Arc::new(Inner {
                factory,
                tasks: Mutex::new(HashMap::new()),
                mailbox: Mutex::new(VecDeque::new()),
                transcript: Mutex::new(Vec::new()),
            }),
        }
    }

    pub async fn launch(
        &self,
        definition: AgentDefinition,
        prompt: impl Into<String>,
        mode: LaunchMode,
    ) -> Result<LaunchResult, AgentError> {
        let prompt = prompt.into();
        let task_id = uuid::Uuid::new_v4().to_string();
        self.record(SubagentEvent::Launched {
            task_id: task_id.clone(),
            agent: definition.name.clone(),
            prompt: prompt.clone(),
        })
        .await;
        let runner = self.inner.factory.create(&definition.profile).await?;
        if mode == LaunchMode::Foreground {
            let outcome = runner
                .run(run_request(&task_id, &definition, &prompt))
                .await;
            self.record(SubagentEvent::Completed {
                task_id,
                outcome: outcome.clone(),
            })
            .await;
            return Ok(LaunchResult::Completed(outcome));
        }
        self.start_background(task_id.clone(), definition, prompt, runner, false)
            .await;
        Ok(LaunchResult::Background { task_id })
    }

    pub async fn status(&self, task_id: &str) -> Option<TaskStatus> {
        self.inner
            .tasks
            .lock()
            .await
            .get(task_id)
            .map(|task| task.status)
    }

    pub async fn outcome(&self, task_id: &str) -> Option<RunOutcome> {
        self.inner
            .tasks
            .lock()
            .await
            .get(task_id)
            .and_then(|task| task.outcome.clone())
    }

    pub async fn stop(&self, task_id: &str) -> Result<(), AgentError> {
        let mut tasks = self.inner.tasks.lock().await;
        let task = tasks
            .get_mut(task_id)
            .ok_or_else(|| protocol_error("subagent_not_found", task_id))?;
        if let Some(handle) = task.handle.take() {
            handle.abort();
        }
        task.status = TaskStatus::Stopped;
        drop(tasks);
        self.record(SubagentEvent::Stopped {
            task_id: task_id.to_string(),
        })
        .await;
        Ok(())
    }

    pub async fn restart(&self, task_id: &str) -> Result<(), AgentError> {
        let (definition, prompt) = {
            let tasks = self.inner.tasks.lock().await;
            let task = tasks
                .get(task_id)
                .ok_or_else(|| protocol_error("subagent_not_found", task_id))?;
            (task.definition.clone(), task.prompt.clone())
        };
        let runner = self.inner.factory.create(&definition.profile).await?;
        self.start_background(task_id.to_string(), definition, prompt, runner, true)
            .await;
        Ok(())
    }

    pub async fn transcript(&self) -> Vec<SubagentEvent> {
        self.inner.transcript.lock().await.clone()
    }

    async fn record(&self, event: SubagentEvent) {
        self.inner.transcript.lock().await.push(event);
    }

    async fn start_background(
        &self,
        task_id: String,
        definition: AgentDefinition,
        prompt: String,
        runner: Box<dyn AgentRunner>,
        restarted: bool,
    ) {
        self.inner.tasks.lock().await.insert(
            task_id.clone(),
            TaskRecord {
                definition: definition.clone(),
                prompt: prompt.clone(),
                status: TaskStatus::Running,
                handle: None,
                outcome: None,
            },
        );
        let manager = self.clone();
        let spawned_id = task_id.clone();
        let run = run_request(&task_id, &definition, &prompt);
        let handle = tokio::spawn(async move {
            let outcome = runner.run(run).await;
            let status = if matches!(outcome, RunOutcome::Failed { .. }) {
                TaskStatus::Failed
            } else {
                TaskStatus::Completed
            };
            if let Some(task) = manager.inner.tasks.lock().await.get_mut(&spawned_id) {
                task.status = status;
                task.outcome = Some(outcome.clone());
                task.handle = None;
            }
            manager
                .inner
                .mailbox
                .lock()
                .await
                .push_back(ExternalRuntimeEvent::Message(Message::new(
                    MessageRole::Assistant,
                    notification(&spawned_id, &outcome),
                )));
            manager
                .record(SubagentEvent::Completed {
                    task_id: spawned_id,
                    outcome,
                })
                .await;
        });
        if let Some(task) = self.inner.tasks.lock().await.get_mut(&task_id) {
            if task.status == TaskStatus::Running {
                task.handle = Some(handle);
            }
        }
        if restarted {
            self.record(SubagentEvent::Restarted { task_id }).await;
        }
    }
}

#[async_trait]
impl RuntimeMailbox for SubagentManager {
    async fn drain(&self) -> Result<Vec<ExternalRuntimeEvent>, AgentError> {
        Ok(self.inner.mailbox.lock().await.drain(..).collect())
    }
}

fn run_request(task_id: &str, definition: &AgentDefinition, prompt: &str) -> RunRequest {
    RunRequest {
        session_id: SessionId::new(format!("subagent:{task_id}")),
        run_id: RunId::new(task_id),
        model: definition.model.clone(),
        workspace_root: definition.workspace_root.clone(),
        history: vec![Message::new(MessageRole::User, prompt)],
        memory: Vec::new(),
        max_iterations: definition.max_iterations,
    }
}

fn notification(task_id: &str, outcome: &RunOutcome) -> String {
    match outcome {
        RunOutcome::Completed { answer, .. } => format!("Subagent {task_id} completed: {answer}"),
        RunOutcome::AwaitingApproval { .. } => format!("Subagent {task_id} is awaiting approval"),
        RunOutcome::Cancelled => format!("Subagent {task_id} was cancelled"),
        RunOutcome::Failed { error } => format!("Subagent {task_id} failed: {error}"),
    }
}

fn protocol_error(code: &str, message: &str) -> AgentError {
    agent_protocol::ProtocolError::new(code, message).into()
}
