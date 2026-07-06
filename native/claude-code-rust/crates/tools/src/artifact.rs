use std::path::PathBuf;

use agent_protocol::{ArtifactRef, ToolError};
use agent_tool_kernel::{ArtifactPort, ArtifactWrite, WorkspaceGrant};
use async_trait::async_trait;
use sha2::{Digest, Sha256};

pub struct FilesystemArtifactStore {
    workspace: WorkspaceGrant,
}

impl FilesystemArtifactStore {
    pub fn new(workspace: WorkspaceGrant) -> Self {
        Self { workspace }
    }
}

#[async_trait]
impl ArtifactPort for FilesystemArtifactStore {
    async fn store(&self, artifact: ArtifactWrite) -> Result<ArtifactRef, ToolError> {
        let artifact_id = uuid::Uuid::new_v4().to_string();
        let name = sanitize_name(&artifact.suggested_name);
        let relative = PathBuf::from(".agent")
            .join("artifacts")
            .join(artifact.run_id.as_str())
            .join(format!("{artifact_id}-{name}"));
        let path = self.workspace.resolve_write(&relative)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
        }
        let temporary = path.with_extension("tmp");
        tokio::fs::write(&temporary, &artifact.bytes)
            .await
            .map_err(io_error)?;
        tokio::fs::rename(&temporary, &path)
            .await
            .map_err(io_error)?;
        let sha256 = format!("{:x}", Sha256::digest(&artifact.bytes));
        Ok(ArtifactRef {
            id: artifact_id,
            relative_path: relative.to_string_lossy().replace('\\', "/"),
            byte_size: artifact.bytes.len() as u64,
            sha256,
            media_type: artifact.media_type,
        })
    }
}

fn sanitize_name(value: &str) -> String {
    let sanitized = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if sanitized.is_empty() {
        "artifact.bin".to_string()
    } else {
        sanitized
    }
}

fn io_error(error: std::io::Error) -> ToolError {
    ToolError::new("artifact_io", error.to_string())
}
