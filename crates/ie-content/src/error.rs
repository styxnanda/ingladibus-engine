//! Content errors: collected, not fail-fast, with file and position.

use std::fmt;

/// One problem found in a pack.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct ContentError {
    /// File the problem is in (pack-relative, `pack:file`), or empty for global problems.
    pub file: String,
    /// 1-based line, if known.
    pub line: Option<u32>,
    /// 1-based column, if known.
    pub column: Option<u32>,
    /// What is wrong, with a hint on how to fix it.
    pub message: String,
}

impl ContentError {
    pub(crate) fn new(file: impl Into<String>, message: impl Into<String>) -> Self {
        ContentError {
            file: file.into(),
            line: None,
            column: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.file.is_empty() {
            write!(f, "{}", self.file)?;
            if let (Some(l), Some(c)) = (self.line, self.column) {
                write!(f, ":{l}:{c}")?;
            }
            write!(f, ": ")?;
        }
        write!(f, "{}", self.message)
    }
}

/// Every problem found while loading a pack.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct ContentErrors(pub Vec<ContentError>);

impl fmt::Display for ContentErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, e) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{e}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ContentErrors {}
