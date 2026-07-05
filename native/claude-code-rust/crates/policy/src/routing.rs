#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Quick,
    AgentLoop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingInput {
    pub query: String,
    pub tools_available: bool,
}

impl RoutingInput {
    pub fn new(query: impl Into<String>, tools_available: bool) -> Self {
        Self {
            query: query.into(),
            tools_available,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimePolicy {
    quick_path_max_chars: usize,
}

impl Default for RuntimePolicy {
    fn default() -> Self {
        Self {
            quick_path_max_chars: 160,
        }
    }
}

impl RuntimePolicy {
    pub fn route(&self, input: &RoutingInput) -> Route {
        let normalized = input.query.to_ascii_lowercase();
        let tool_intent = [
            "edit", "write", "create", "delete", "run", "search", "file", "project",
        ]
        .iter()
        .any(|keyword| normalized.split_whitespace().any(|word| word == *keyword));
        if input.query.chars().count() <= self.quick_path_max_chars
            && !(input.tools_available && tool_intent)
        {
            Route::Quick
        } else {
            Route::AgentLoop
        }
    }
}
