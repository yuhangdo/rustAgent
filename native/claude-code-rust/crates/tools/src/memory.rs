use std::sync::Arc;

use agent_memory::{
    EpisodeQuery, MemoryId, MemoryKind, MemoryRecord, MemoryScope, MemoryScopeKind, MemoryService,
    RecallQuery,
};
use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolConcurrency, ToolExecutionContext, ToolOutput, ToolRegistry,
    ToolRegistryError, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};

pub fn register_memory_tools(
    registry: &mut ToolRegistry,
    memory: Arc<dyn MemoryService>,
) -> Result<(), ToolRegistryError> {
    registry.register(Arc::new(MemorySearchTool::new(memory.clone())))?;
    registry.register(Arc::new(MemoryGetTool::new(memory.clone())))?;
    registry.register(Arc::new(MemoryWriteTool::new(memory.clone())))?;
    registry.register(Arc::new(MemoryForgetTool::new(memory)))?;
    Ok(())
}

pub struct MemorySearchTool {
    memory: Arc<dyn MemoryService>,
}

impl MemorySearchTool {
    pub fn new(memory: Arc<dyn MemoryService>) -> Self {
        Self { memory }
    }
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only(
            "memory_search",
            "Search active long-term memories in one explicit scope",
            json!({
                "type": "object",
                "required": ["query", "scope_kind", "scope_key"],
                "properties": {
                    "query": {"type": "string"},
                    "scope_kind": scope_kind_schema(),
                    "scope_key": {"type": "string"},
                    "kind": memory_kind_schema(),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20},
                    "min_score": {"type": "number", "minimum": 0, "maximum": 1},
                    "token_budget": {"type": "integer", "minimum": 1},
                    "include_episodes": {"type": "boolean", "default": true}
                }
            }),
        )
    }

    async fn execute(
        &self,
        input: Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let scope = parse_scope(&input)?;
        let text = required_string(&input, "query")?;
        let mut query =
            RecallQuery::new(text.clone(), vec![scope.clone()]).map_err(memory_error)?;
        if let Some(limit) = input.get("limit").and_then(Value::as_u64) {
            query = query.with_limit(limit as usize);
        }
        if let Some(min_score) = input.get("min_score").and_then(Value::as_f64) {
            query = query.with_min_score(min_score as f32);
        }
        if let Some(budget) = input.get("token_budget").and_then(Value::as_u64) {
            query = query.with_token_budget(budget as usize);
        }
        if let Some(kind) = optional_string(&input, "kind")? {
            query = query.with_kind(parse_kind(kind)?);
        }
        let bundle = self.memory.recall(query).await.map_err(memory_error)?;
        let episodes = if input
            .get("include_episodes")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            let mut episode_query = EpisodeQuery::new(text, vec![scope]).map_err(memory_error)?;
            if let Some(limit) = input.get("limit").and_then(Value::as_u64) {
                episode_query.limit = (limit as usize).clamp(1, 20);
            }
            self.memory
                .search_episodes(episode_query)
                .await
                .map_err(memory_error)?
        } else {
            Vec::new()
        };
        let evidence = bundle
            .evidence
            .into_iter()
            .map(|item| {
                let mut value = serde_json::to_value(item.record).expect("memory is serializable");
                value["score"] = json!(item.score);
                value
            })
            .collect::<Vec<_>>();
        Ok(ToolOutput::json(json!({
            "evidence": evidence,
            "episodes": episodes,
            "estimated_tokens": bundle.estimated_tokens,
            "rejected_candidates": bundle.rejected_candidates
        })))
    }
}

pub struct MemoryGetTool {
    memory: Arc<dyn MemoryService>,
}

impl MemoryGetTool {
    pub fn new(memory: Arc<dyn MemoryService>) -> Self {
        Self { memory }
    }
}

#[async_trait]
impl Tool for MemoryGetTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only(
            "memory_get",
            "Get one long-term memory by id",
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {"id": {"type": "string"}}
            }),
        )
    }

    async fn execute(
        &self,
        input: Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let id = MemoryId::new(required_string(&input, "id")?);
        let record = self
            .memory
            .get(&id)
            .await
            .map_err(memory_error)?
            .ok_or_else(|| ToolError::new("memory_not_found", format!("memory {id} not found")))?;
        Ok(ToolOutput::json(
            serde_json::to_value(record).map_err(json_error)?,
        ))
    }
}

pub struct MemoryWriteTool {
    memory: Arc<dyn MemoryService>,
}

impl MemoryWriteTool {
    pub fn new(memory: Arc<dyn MemoryService>) -> Self {
        Self { memory }
    }
}

#[async_trait]
impl Tool for MemoryWriteTool {
    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::read_only(
            "memory_write",
            "Write a validated long-term memory; never store credentials or secrets",
            json!({
                "type": "object",
                "required": ["scope_kind", "scope_key", "kind", "content"],
                "properties": {
                    "scope_kind": scope_kind_schema(),
                    "scope_key": {"type": "string"},
                    "kind": memory_kind_schema(),
                    "content": {"type": "string"},
                    "confidence": {"type": "number", "minimum": 0, "maximum": 1},
                    "importance": {"type": "number", "minimum": 0, "maximum": 1},
                    "tags": {"type": "array", "items": {"type": "string"}},
                    "sources": {"type": "array", "items": {"type": "string"}},
                    "supersedes": {"type": "array", "items": {"type": "string"}}
                }
            }),
        );
        spec.access = ToolAccess::Write;
        spec.concurrency = ToolConcurrency::Serial;
        spec
    }

    async fn execute(
        &self,
        input: Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let scope = parse_scope(&input)?;
        let kind = parse_kind(required_string(&input, "kind")?.as_str())?;
        let mut builder = MemoryRecord::builder(scope, kind, required_string(&input, "content")?);
        if let Some(value) = input.get("confidence").and_then(Value::as_f64) {
            builder = builder.confidence(value as f32);
        }
        if let Some(value) = input.get("importance").and_then(Value::as_f64) {
            builder = builder.importance(value as f32);
        }
        for tag in string_array(&input, "tags")? {
            builder = builder.tag(tag);
        }
        for source in string_array(&input, "sources")? {
            builder = builder.source(source);
        }
        for id in string_array(&input, "supersedes")? {
            builder = builder.supersedes(MemoryId::new(id));
        }
        let record = self
            .memory
            .remember(builder.build().map_err(memory_error)?)
            .await
            .map_err(memory_error)?;
        Ok(ToolOutput::json(
            serde_json::to_value(record).map_err(json_error)?,
        ))
    }
}

pub struct MemoryForgetTool {
    memory: Arc<dyn MemoryService>,
}

impl MemoryForgetTool {
    pub fn new(memory: Arc<dyn MemoryService>) -> Self {
        Self { memory }
    }
}

#[async_trait]
impl Tool for MemoryForgetTool {
    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::read_only(
            "memory_forget",
            "Soft-delete one long-term memory while preserving its audit record",
            json!({
                "type": "object",
                "required": ["id", "reason"],
                "properties": {
                    "id": {"type": "string"},
                    "reason": {"type": "string"}
                }
            }),
        );
        spec.access = ToolAccess::Write;
        spec.concurrency = ToolConcurrency::Serial;
        spec
    }

    async fn execute(
        &self,
        input: Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let id = MemoryId::new(required_string(&input, "id")?);
        let reason = required_string(&input, "reason")?;
        self.memory
            .forget(&id, &reason)
            .await
            .map_err(memory_error)?;
        Ok(ToolOutput::json(
            json!({"id": id.as_str(), "forgotten": true}),
        ))
    }
}

fn parse_scope(input: &Value) -> Result<MemoryScope, ToolError> {
    let kind = match required_string(input, "scope_kind")?.as_str() {
        "user" => MemoryScopeKind::User,
        "project" => MemoryScopeKind::Project,
        "agent" => MemoryScopeKind::Agent,
        "team" => MemoryScopeKind::Team,
        _ => return Err(invalid("scope_kind must be user, project, agent, or team")),
    };
    let key = required_string(input, "scope_key")?;
    if key.trim().is_empty() {
        return Err(invalid("scope_key must not be empty"));
    }
    Ok(MemoryScope::new(kind, key))
}

fn parse_kind(value: &str) -> Result<MemoryKind, ToolError> {
    match value {
        "fact" => Ok(MemoryKind::Fact),
        "preference" => Ok(MemoryKind::Preference),
        "procedure" => Ok(MemoryKind::Procedure),
        "gotcha" => Ok(MemoryKind::Gotcha),
        "core" => Ok(MemoryKind::Core),
        _ => Err(invalid(
            "kind must be fact, preference, procedure, gotcha, or core",
        )),
    }
}

fn required_string(input: &Value, field: &str) -> Result<String, ToolError> {
    input
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{field} must be a non-empty string")))
}

fn optional_string<'a>(input: &'a Value, field: &str) -> Result<Option<&'a str>, ToolError> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| invalid(format!("{field} must be a string"))),
    }
}

fn string_array(input: &Value, field: &str) -> Result<Vec<String>, ToolError> {
    let Some(value) = input.get(field) else {
        return Ok(Vec::new());
    };
    let values = value
        .as_array()
        .ok_or_else(|| invalid(format!("{field} must be an array of strings")))?;
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("{field} must contain only strings")))
        })
        .collect()
}

fn scope_kind_schema() -> Value {
    json!({"type": "string", "enum": ["user", "project", "agent", "team"]})
}

fn memory_kind_schema() -> Value {
    json!({"type": "string", "enum": ["fact", "preference", "procedure", "gotcha", "core"]})
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::new("invalid_tool_input", message)
}

fn memory_error(error: agent_memory::MemoryError) -> ToolError {
    ToolError::new("memory_error", error.to_string())
}

fn json_error(error: serde_json::Error) -> ToolError {
    ToolError::new("tool_json", error.to_string())
}
