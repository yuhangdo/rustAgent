use std::sync::Arc;

use agent_context::ContextEngine;
use agent_policy::RuntimePolicy;
use agent_protocol::{Cancellation, ModelGateway, RunEvent, RunEventSink, RuntimeMailbox};
use agent_tool_kernel::{ToolExecutionPort, ToolSpec};
use async_trait::async_trait;

#[derive(Clone)]
pub struct RuntimePorts {
    pub model: Arc<dyn ModelGateway>,
    pub context: Arc<dyn ContextEngine>,
    pub tools: Arc<dyn ToolExecutionPort>,
    pub policy: Arc<RuntimePolicy>,
    pub cancellation: Arc<dyn Cancellation>,
    pub events: Arc<dyn RunEventSink>,
    pub mailbox: Option<Arc<dyn RuntimeMailbox>>,
    pub tool_specs: Vec<ToolSpec>,
}

impl RuntimePorts {
    pub fn new(
        model: Arc<dyn ModelGateway>,
        context: Arc<dyn ContextEngine>,
        tools: Arc<dyn ToolExecutionPort>,
        policy: Arc<RuntimePolicy>,
        cancellation: Arc<dyn Cancellation>,
    ) -> Self {
        Self {
            model,
            context,
            tools,
            policy,
            cancellation,
            events: Arc::new(NoopRunEventSink),
            mailbox: None,
            tool_specs: Vec::new(),
        }
    }

    pub fn with_event_sink(mut self, events: Arc<dyn RunEventSink>) -> Self {
        self.events = events;
        self
    }

    pub fn with_mailbox(mut self, mailbox: Arc<dyn RuntimeMailbox>) -> Self {
        self.mailbox = Some(mailbox);
        self
    }

    pub fn with_tool_specs(mut self, tool_specs: Vec<ToolSpec>) -> Self {
        self.tool_specs = tool_specs;
        self
    }
}

struct NoopRunEventSink;

#[async_trait]
impl RunEventSink for NoopRunEventSink {
    async fn emit(&self, _event: RunEvent) {}
}
