use std::collections::HashMap;

use agent_protocol::{AgentError, SessionId};
use async_trait::async_trait;
use tokio::sync::RwLock;

use crate::SessionEvent;

#[async_trait]
pub trait SessionStore: Send + Sync {
    async fn events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, AgentError>;
    async fn append(&self, session_id: &SessionId, event: SessionEvent) -> Result<(), AgentError>;
}

#[derive(Default)]
pub struct InMemorySessionStore {
    sessions: RwLock<HashMap<SessionId, Vec<SessionEvent>>>,
}

#[async_trait]
impl SessionStore for InMemorySessionStore {
    async fn events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, AgentError> {
        Ok(self
            .sessions
            .read()
            .await
            .get(session_id)
            .cloned()
            .unwrap_or_default())
    }

    async fn append(&self, session_id: &SessionId, event: SessionEvent) -> Result<(), AgentError> {
        self.sessions
            .write()
            .await
            .entry(session_id.clone())
            .or_default()
            .push(event);
        Ok(())
    }
}
