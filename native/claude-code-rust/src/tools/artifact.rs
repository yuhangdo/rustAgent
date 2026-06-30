use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::ArtifactRef;

#[derive(Debug, Clone)]
pub struct ArtifactStore {
    root: PathBuf,
}

impl ArtifactStore {
    pub fn new(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn write_text(&self, run_id: &str, text: &str) -> io::Result<ArtifactRef> {
        let run_directory = self.root.join(safe_component(run_id));
        fs::create_dir_all(&run_directory)?;
        let artifact_id = Uuid::new_v4().to_string();
        let relative_path =
            PathBuf::from(safe_component(run_id)).join(format!("{artifact_id}.txt"));
        let path = self.root.join(&relative_path);
        fs::write(&path, text.as_bytes())?;

        let mut hasher = Sha256::new();
        hasher.update(text.as_bytes());
        Ok(ArtifactRef {
            artifact_id,
            relative_path: relative_path.to_string_lossy().replace('\\', "/"),
            byte_size: text.len() as u64,
            sha256: format!("{:x}", hasher.finalize()),
            media_type: "text/plain; charset=utf-8".into(),
        })
    }

    pub fn read(&self, artifact: &ArtifactRef) -> io::Result<String> {
        let relative = Path::new(&artifact.relative_path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "artifact path escapes the result store",
            ));
        }
        fs::read_to_string(self.root.join(relative))
    }
}

fn safe_component(value: &str) -> String {
    let filtered: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if filtered.is_empty() {
        "run".into()
    } else {
        filtered
    }
}
