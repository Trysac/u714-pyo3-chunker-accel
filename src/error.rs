use std::fmt;

/// Error type for all chunking and parsing operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkerError {
    code: &'static str,
    message: String,
}

impl ChunkerError {
    /// Creates an error for invalid options.
    #[must_use]
    pub fn invalid_options(message: impl Into<String>) -> Self {
        Self {
            code: "invalid_options",
            message: message.into(),
        }
    }

    /// Creates an error for input exceeding the size limit.
    #[must_use]
    pub fn input_too_large(message: impl Into<String>) -> Self {
        Self {
            code: "input_too_large",
            message: message.into(),
        }
    }

    /// Creates an error for a token counter that is not callable, fails, or returns a non-integer.
    #[must_use]
    pub fn invalid_counter(message: impl Into<String>) -> Self {
        Self {
            code: "invalid_counter",
            message: message.into(),
        }
    }

    /// Returns the machine-readable error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// Returns the human-readable error message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ChunkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ChunkerError {}
