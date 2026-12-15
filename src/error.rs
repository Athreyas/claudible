use std::fmt;

/// Every failure says what failed, why, and how to fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudibleError {
    pub what: String,
    pub why: String,
    pub fix: String,
}

impl ClaudibleError {
    pub fn new(what: impl Into<String>, why: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            why: why.into(),
            fix: fix.into(),
        }
    }
}

impl fmt::Display for ClaudibleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}. {}", self.what, self.why, self.fix)
    }
}

impl std::error::Error for ClaudibleError {}

pub type Result<T> = std::result::Result<T, ClaudibleError>;
