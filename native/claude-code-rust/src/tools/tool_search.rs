use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::{
    InterruptBehavior, Tool, ToolAccess, ToolConcurrency, ToolError, ToolOutput, ToolRenderKind,
    ToolSource, ToolSpec,
};

pub const TOOL_SEARCH_NAME: &str = "tool_search";

pub struct ToolSearchTool {
    candidates: Vec<ToolSpec>,
}

impl ToolSearchTool {
    pub fn new(candidates: Vec<ToolSpec>) -> Self {
        Self { candidates }
    }
}

#[async_trait]
impl Tool for ToolSearchTool {
    fn name(&self) -> &str {
        TOOL_SEARCH_NAME
    }

    fn description(&self) -> &str {
        "Search deferred local, MCP, and plugin tools and load matching schemas for this run."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["query"],
            "properties": {
                "query": {"type": "string"},
                "max_results": {"type": "integer"}
            }
        })
    }

    fn access(&self) -> ToolAccess {
        ToolAccess::Internal
    }

    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: TOOL_SEARCH_NAME.into(),
            aliases: Vec::new(),
            description: self.description().into(),
            activity_description: "Searching available tools".into(),
            input_schema: self.input_schema(),
            output_schema: None,
            source: ToolSource::Internal,
            access: ToolAccess::Internal,
            concurrency: ToolConcurrency::Safe,
            interrupt: InterruptBehavior::Cancel,
            path_fields: Vec::new(),
            max_result_chars: 12_000,
            render_kind: ToolRenderKind::Json,
            deferred: false,
            always_load: true,
            available: true,
        }
    }

    async fn execute(&self, input: Value) -> Result<ToolOutput, ToolError> {
        let query = input
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let max_results = input
            .get("max_results")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 32) as usize;
        let query_terms: Vec<_> = query.split_whitespace().collect();
        let matches: Vec<_> = self
            .candidates
            .iter()
            .filter(|spec| {
                let haystack = format!("{} {}", spec.name, spec.description).to_ascii_lowercase();
                query_terms.is_empty() || query_terms.iter().all(|term| haystack.contains(term))
            })
            .take(max_results)
            .cloned()
            .collect();
        let loaded_tools: Vec<_> = matches.iter().map(|spec| spec.name.clone()).collect();
        let content = json!({
            "tools": matches.iter().map(|spec| json!({
                "name": spec.name,
                "description": spec.description,
                "input_schema": spec.input_schema,
                "source": spec.source,
                "access": spec.access,
            })).collect::<Vec<_>>()
        });
        let mut metadata = HashMap::new();
        metadata.insert("loaded_tools".into(), json!(loaded_tools));
        Ok(ToolOutput {
            output_type: "json".into(),
            content: content.to_string(),
            metadata,
        })
    }
}
