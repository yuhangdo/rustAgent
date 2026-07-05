use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDefinition {
    pub name: String,
    pub profile: String,
    pub model: String,
    pub system_prompt: String,
    pub workspace_root: PathBuf,
    pub max_iterations: usize,
}

impl AgentDefinition {
    pub fn new(name: impl Into<String>, profile: impl Into<String>) -> Self {
        let profile = profile.into();
        Self {
            name: name.into(),
            model: profile.clone(),
            profile,
            system_prompt: String::new(),
            workspace_root: PathBuf::from("."),
            max_iterations: 16,
        }
    }
}
