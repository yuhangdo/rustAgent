use agent_protocol::{
    AgentError, FinishReason, ModelEvent, ModelRequest, ModelToolCall, RunEvent, Usage,
};
use futures::StreamExt;

use crate::RuntimePorts;

pub struct ModelStep {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ModelToolCall>,
    pub usage: Usage,
    pub finish_reason: FinishReason,
}

pub async fn execute(request: ModelRequest, ports: &RuntimePorts) -> Result<ModelStep, AgentError> {
    let mut stream = ports.model.stream(request).await?;
    let mut step = ModelStep {
        text: String::new(),
        reasoning: String::new(),
        tool_calls: Vec::new(),
        usage: Usage::default(),
        finish_reason: FinishReason::Stop,
    };
    while let Some(event) = stream.next().await {
        let event = event?;
        ports.events.emit(RunEvent::Model(event.clone())).await;
        match event {
            ModelEvent::TextDelta(delta) => step.text.push_str(&delta),
            ModelEvent::ReasoningDelta(delta) => step.reasoning.push_str(&delta),
            ModelEvent::ToolCall(call) => step.tool_calls.push(call),
            ModelEvent::Usage(usage) => step.usage = usage,
            ModelEvent::Finished(reason) => step.finish_reason = reason,
        }
    }
    Ok(step)
}
