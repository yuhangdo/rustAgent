use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolExecutionContext, ToolOutput, ToolPathAccess, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use walkdir::WalkDir;

pub struct FileReadTool;
pub struct FileWriteTool;
pub struct FileEditTool;
pub struct ListFilesTool;
pub struct SearchTool;

#[async_trait]
impl Tool for FileReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only("file_read", "Read a UTF-8 file", path_schema())
            .with_alias("read_file")
            .with_path_field("path", ToolPathAccess::Read)
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let path = context
            .workspace
            .resolve_read(required_string(&input, "path")?)?;
        let content = tokio::fs::read_to_string(path).await.map_err(io_error)?;
        Ok(ToolOutput::text(content))
    }
}

#[async_trait]
impl Tool for FileWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only(
            "file_write",
            "Write a UTF-8 file",
            json!({
                "type": "object", "required": ["path", "content"],
                "properties": {"path": {"type": "string"}, "content": {"type": "string"}}
            }),
        )
        .with_alias("write_file")
        .with_access(ToolAccess::Write)
        .with_path_field("path", ToolPathAccess::Write)
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let path = context
            .workspace
            .resolve_write(required_string(&input, "path")?)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
        }
        tokio::fs::write(&path, required_string(&input, "content")?)
            .await
            .map_err(io_error)?;
        Ok(ToolOutput::text(format!("wrote {}", path.display())))
    }
}

#[async_trait]
impl Tool for FileEditTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only("file_edit", "Replace one exact string in a UTF-8 file", json!({
            "type": "object", "required": ["path", "old_text", "new_text"],
            "properties": {"path": {"type": "string"}, "old_text": {"type": "string"}, "new_text": {"type": "string"}}
        }))
        .with_alias("edit_file")
        .with_access(ToolAccess::Write)
        .with_path_field("path", ToolPathAccess::Write)
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let path = context
            .workspace
            .resolve_read(required_string(&input, "path")?)?;
        let content = tokio::fs::read_to_string(&path).await.map_err(io_error)?;
        let old = required_string(&input, "old_text")?;
        let occurrences = content.matches(old).count();
        if occurrences != 1 {
            return Err(ToolError::new(
                "edit_match_count",
                format!("expected one match, found {occurrences}"),
            ));
        }
        let updated = content.replacen(old, required_string(&input, "new_text")?, 1);
        tokio::fs::write(&path, updated).await.map_err(io_error)?;
        Ok(ToolOutput::text(format!("edited {}", path.display())))
    }
}

#[async_trait]
impl Tool for ListFilesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only("list_files", "List files below a workspace path", json!({
            "type": "object", "properties": {"path": {"type": "string"}, "max_depth": {"type": "integer"}}
        }))
        .with_path_field("path", ToolPathAccess::Read)
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let raw = input.get("path").and_then(Value::as_str).unwrap_or(".");
        let root = context.workspace.resolve_read(raw)?;
        let depth = input.get("max_depth").and_then(Value::as_u64).unwrap_or(4) as usize;
        let workspace = context.workspace.root().to_path_buf();
        let entries = tokio::task::spawn_blocking(move || {
            WalkDir::new(root)
                .max_depth(depth)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|entry| entry.path() != workspace)
                .map(|entry| {
                    entry
                        .path()
                        .strip_prefix(&workspace)
                        .unwrap_or(entry.path())
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(join_error)?;
        Ok(ToolOutput::text(entries.join("\n")))
    }
}

#[async_trait]
impl Tool for SearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only("search", "Search UTF-8 workspace files for text", json!({
            "type": "object", "required": ["query"],
            "properties": {"query": {"type": "string"}, "path": {"type": "string"}, "max_results": {"type": "integer"}}
        }))
        .with_path_field("path", ToolPathAccess::Read)
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let query = required_string(&input, "query")?.to_owned();
        let root = context
            .workspace
            .resolve_read(input.get("path").and_then(Value::as_str).unwrap_or("."))?;
        let workspace = context.workspace.root().to_path_buf();
        let max = input
            .get("max_results")
            .and_then(Value::as_u64)
            .unwrap_or(100) as usize;
        let matches = tokio::task::spawn_blocking(move || {
            let mut results = Vec::new();
            for entry in WalkDir::new(root)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_file())
            {
                let Ok(content) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                for (index, line) in content.lines().enumerate() {
                    if line.contains(&query) {
                        let path = entry
                            .path()
                            .strip_prefix(&workspace)
                            .unwrap_or(entry.path());
                        results.push(format!("{}:{}:{}", path.display(), index + 1, line.trim()));
                        if results.len() >= max {
                            return results;
                        }
                    }
                }
            }
            results
        })
        .await
        .map_err(join_error)?;
        Ok(ToolOutput::text(matches.join("\n")))
    }
}

fn path_schema() -> Value {
    json!({"type": "object", "required": ["path"], "properties": {"path": {"type": "string"}}})
}

fn required_string<'a>(input: &'a Value, field: &str) -> Result<&'a str, ToolError> {
    input
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::new("invalid_tool_input", format!("{field} must be a string")))
}

fn io_error(error: std::io::Error) -> ToolError {
    ToolError::new("tool_io", error.to_string())
}
fn join_error(error: tokio::task::JoinError) -> ToolError {
    ToolError::new("tool_join", error.to_string())
}
