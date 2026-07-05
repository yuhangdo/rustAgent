use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use agent_protocol::ToolError;

#[derive(Debug, Clone)]
pub struct WorkspaceGrant {
    root: PathBuf,
}

impl WorkspaceGrant {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, ToolError> {
        let root = std::fs::canonicalize(root.as_ref()).map_err(io_error)?;
        if !root.is_dir() {
            return Err(error(
                "workspace_not_directory",
                format!("not a directory: {}", root.display()),
            ));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve_read(&self, raw: impl AsRef<Path>) -> Result<PathBuf, ToolError> {
        let path = self.resolve(raw)?;
        if !path.exists() {
            return Err(error(
                "path_not_found",
                format!("path does not exist: {}", path.display()),
            ));
        }
        Ok(path)
    }

    pub fn resolve_write(&self, raw: impl AsRef<Path>) -> Result<PathBuf, ToolError> {
        self.resolve(raw)
    }

    fn resolve(&self, raw: impl AsRef<Path>) -> Result<PathBuf, ToolError> {
        let raw = raw.as_ref();
        if raw.as_os_str().is_empty() || raw.components().any(|part| part == Component::ParentDir) {
            return Err(error(
                "workspace_boundary_violation",
                format!("invalid workspace path: {}", raw.display()),
            ));
        }
        let candidate = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            self.root.join(raw)
        };
        let mut existing = candidate.clone();
        let mut missing = Vec::<OsString>::new();
        while !existing.exists() {
            let name = existing
                .file_name()
                .ok_or_else(|| error("workspace_boundary_violation", "no existing ancestor"))?;
            missing.push(name.to_os_string());
            if !existing.pop() {
                return Err(error(
                    "workspace_boundary_violation",
                    "no existing ancestor",
                ));
            }
        }
        let mut resolved = std::fs::canonicalize(existing).map_err(io_error)?;
        if !resolved.starts_with(&self.root) {
            return Err(error(
                "workspace_boundary_violation",
                format!("path escapes workspace: {}", candidate.display()),
            ));
        }
        for part in missing.into_iter().rev() {
            resolved.push(part);
        }
        Ok(resolved)
    }
}

fn io_error(value: std::io::Error) -> ToolError {
    error("workspace_io", value.to_string())
}
fn error(code: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::new(code, message)
}
