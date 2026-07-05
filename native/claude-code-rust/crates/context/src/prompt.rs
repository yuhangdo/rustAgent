use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptSectionSource {
    Identity,
    Project,
    Memory,
    Extension,
    Runtime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptSection {
    pub id: String,
    pub priority: i32,
    pub content: String,
    pub source: PromptSectionSource,
    pub required: bool,
    pub cache_boundary: bool,
}

impl PromptSection {
    pub fn new(id: impl Into<String>, priority: i32, content: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            priority,
            content: content.into(),
            source: PromptSectionSource::Runtime,
            required: false,
            cache_boundary: false,
        }
    }

    pub fn from_source(mut self, source: PromptSectionSource) -> Self {
        self.source = source;
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn cache_boundary(mut self) -> Self {
        self.cache_boundary = true;
        self
    }
}
