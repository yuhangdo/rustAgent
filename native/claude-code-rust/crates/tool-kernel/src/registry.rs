use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::Tool;

#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
    aliases: HashMap<String, String>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<(), ToolRegistryError> {
        let spec = tool.spec();
        let mut claimed = Vec::with_capacity(spec.aliases.len() + 1);
        claimed.push(spec.name.clone());
        claimed.extend(spec.aliases.iter().cloned());
        for name in &claimed {
            let duplicate_in_spec = claimed
                .iter()
                .filter(|candidate| *candidate == name)
                .count()
                > 1;
            if name.trim().is_empty()
                || duplicate_in_spec
                || self.tools.contains_key(name)
                || self.aliases.contains_key(name)
            {
                return Err(ToolRegistryError::new(name));
            }
        }
        for alias in spec.aliases {
            self.aliases.insert(alias, spec.name.clone());
        }
        self.tools.insert(spec.name, tool);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        let canonical = self.aliases.get(name).map_or(name, String::as_str);
        self.tools.get(canonical).cloned()
    }

    pub fn specs(&self) -> Vec<crate::ToolSpec> {
        let mut specs = self
            .tools
            .values()
            .map(|tool| tool.spec())
            .collect::<Vec<_>>();
        specs.sort_by(|left, right| left.name.cmp(&right.name));
        specs
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRegistryError {
    pub name: String,
}

impl ToolRegistryError {
    fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl fmt::Display for ToolRegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "tool name or alias collision: {}", self.name)
    }
}

impl std::error::Error for ToolRegistryError {}
