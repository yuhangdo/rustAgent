#[derive(Debug)]
pub struct GatewayClientError {
    pub code: &'static str,
    pub message: String,
}

impl GatewayClientError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for GatewayClientError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for GatewayClientError {}

impl From<reqwest::Error> for GatewayClientError {
    fn from(error: reqwest::Error) -> Self {
        Self::new("http", error.to_string())
    }
}

impl From<serde_json::Error> for GatewayClientError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("json", error.to_string())
    }
}

pub type GatewayResult<T> = Result<T, GatewayClientError>;
