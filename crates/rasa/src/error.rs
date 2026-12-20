//! The errors of Rasa: a text that does not parse, and a rule that fails when it runs.

use std::fmt;

/// A text that is not a Rasa rule. `at` is the character position in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub at: usize,
}

impl ParseError {
    pub fn new(message: impl Into<String>, at: usize) -> Self {
        Self {
            message: message.into(),
            at,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "at character {}: {}", self.at, self.message)
    }
}

impl std::error::Error for ParseError {}

/// A rule that fails while it runs or is checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub message: String,
}

impl RuntimeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

/// Either kind of error, for callers that treat both the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RasaError {
    Parse(ParseError),
    Runtime(RuntimeError),
}

impl fmt::Display for RasaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RasaError::Parse(error) => write!(formatter, "syntax error {error}"),
            RasaError::Runtime(error) => write!(formatter, "runtime error: {error}"),
        }
    }
}

impl std::error::Error for RasaError {}

impl From<ParseError> for RasaError {
    fn from(error: ParseError) -> Self {
        RasaError::Parse(error)
    }
}

impl From<RuntimeError> for RasaError {
    fn from(error: RuntimeError) -> Self {
        RasaError::Runtime(error)
    }
}
