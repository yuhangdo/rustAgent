use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{
    AgentError, AgentRunner, RunOutcome, RunRequest, RuntimeFactory, RuntimeMailbox,
    TerminationReason, Usage,
};
use agent_subagent::{AgentDefinition, LaunchMode, LaunchResult, SubagentManager, TaskStatus};
use async_trait::async_trait;

struct FakeFactory;
struct FakeRunner;

#[async_trait]
impl RuntimeFactory for FakeFactory {
    async fn create(&self, _profile: &str) -> Result<Box<dyn AgentRunner>, AgentError> {
        Ok(Box::new(FakeRunner))
    }
}

#[async_trait]
impl AgentRunner for FakeRunner {
    async fn run(&self, request: RunRequest) -> RunOutcome {
        if request
            .history
            .last()
            .is_some_and(|message| message.content == "slow")
        {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        RunOutcome::Completed {
            answer: "child done".into(),
            reasoning: None,
            usage: Usage::default(),
            termination: TerminationReason::FinalAnswer,
        }
    }
}

#[tokio::test]
async fn foreground_runs_return_directly_and_keep_a_sidechain() {
    let manager = SubagentManager::new(Arc::new(FakeFactory));
    let result = manager
        .launch(
            AgentDefinition::new("reviewer", "fake"),
            "review",
            LaunchMode::Foreground,
        )
        .await
        .unwrap();

    assert!(matches!(
        result,
        LaunchResult::Completed(RunOutcome::Completed { .. })
    ));
    assert_eq!(manager.transcript().await.len(), 2);
}

#[tokio::test]
async fn background_completion_notifies_the_runtime_mailbox() {
    let manager = SubagentManager::new(Arc::new(FakeFactory));
    let LaunchResult::Background { task_id } = manager
        .launch(
            AgentDefinition::new("reviewer", "fake"),
            "review",
            LaunchMode::Background,
        )
        .await
        .unwrap()
    else {
        panic!()
    };

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if manager.status(&task_id).await == Some(TaskStatus::Completed) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(manager.drain().await.unwrap().len(), 1);
}

#[tokio::test]
async fn stopped_tasks_can_be_restarted() {
    let manager = SubagentManager::new(Arc::new(FakeFactory));
    let LaunchResult::Background { task_id } = manager
        .launch(
            AgentDefinition::new("worker", "fake"),
            "slow",
            LaunchMode::Background,
        )
        .await
        .unwrap()
    else {
        panic!()
    };
    manager.stop(&task_id).await.unwrap();
    assert_eq!(manager.status(&task_id).await, Some(TaskStatus::Stopped));

    manager.restart(&task_id).await.unwrap();
    assert_eq!(manager.status(&task_id).await, Some(TaskStatus::Running));
    manager.stop(&task_id).await.unwrap();
}
