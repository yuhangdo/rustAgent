use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, Result};

#[derive(Debug, Clone)]
pub struct WorkspaceGrant {
    root: PathBuf,
}

impl WorkspaceGrant {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = std::fs::canonicalize(root.as_ref())?;
        if !root.is_dir() {
            return Err(anyhow!(
                "Workspace root is not a directory: {}",
                root.display()
            ));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve_read(&self, raw: impl AsRef<Path>) -> Result<PathBuf> {
        let resolved = self.resolve(raw)?;
        if !resolved.exists() {
            return Err(anyhow!(
                "Workspace read path does not exist: {}",
                resolved.display()
            ));
        }
        Ok(resolved)
    }

    pub fn resolve_write(&self, raw: impl AsRef<Path>) -> Result<PathBuf> {
        self.resolve(raw)
    }

    fn resolve(&self, raw: impl AsRef<Path>) -> Result<PathBuf> {
        let raw = raw.as_ref();
        if raw.as_os_str().is_empty() {
            return Err(anyhow!("Workspace path cannot be empty"));
        }
        if raw
            .components()
            .any(|component| component == Component::ParentDir)
        {
            return Err(anyhow!(
                "Workspace path cannot contain parent traversal: {}",
                raw.display()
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
                .ok_or_else(|| anyhow!("No existing ancestor for path: {}", candidate.display()))?;
            missing.push(name.to_os_string());
            if !existing.pop() {
                return Err(anyhow!(
                    "No existing ancestor for path: {}",
                    candidate.display()
                ));
            }
        }

        let mut resolved = std::fs::canonicalize(&existing)?;
        if !resolved.starts_with(&self.root) {
            return Err(anyhow!(
                "Path escapes workspace root {}: {}",
                self.root.display(),
                candidate.display()
            ));
        }
        for component in missing.into_iter().rev() {
            resolved.push(component);
        }
        Ok(resolved)
    }
}
