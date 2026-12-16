use std::fmt;

use crate::payload::ImagePayload;
use crate::settings::Effort;

/// One request to Claude; the image comes before the text in the user message.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelRequest {
    pub system: String,
    pub user_text: String,
    pub image: Option<ImagePayload>,
    pub max_tokens: u32,
    /// Overrides the configured effort for this request.
    pub effort: Option<Effort>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    MissingApiKey,
    Unauthorized,
    RateLimited,
    Overloaded,
    Network,
    /// The answer stopped with the refusal stop reason.
    Refused,
    /// The answer reached max_tokens.
    Truncated,
    Other(String),
}

impl ModelError {
    /// Whether the same request may succeed when tried again.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            ModelError::RateLimited | ModelError::Overloaded | ModelError::Network
        )
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::MissingApiKey => f.write_str("No API key is configured."),
            ModelError::Unauthorized => f.write_str("The API key was rejected."),
            ModelError::RateLimited => f.write_str("The rate limit was reached."),
            ModelError::Overloaded => f.write_str("The service is overloaded."),
            ModelError::Network => f.write_str("The service could not be reached."),
            ModelError::Refused => f.write_str("Claude declined the request."),
            ModelError::Truncated => f.write_str("The answer reached the output limit."),
            ModelError::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ModelError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_load_and_connection_errors_are_transient() {
        assert!(ModelError::RateLimited.is_transient());
        assert!(ModelError::Overloaded.is_transient());
        assert!(ModelError::Network.is_transient());
        assert!(!ModelError::Unauthorized.is_transient());
        assert!(!ModelError::Truncated.is_transient());
        assert!(!ModelError::Other("x".to_owned()).is_transient());
    }
}
