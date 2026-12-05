//! What a command of the line tool hands back: output and an exit code (FR-AUT-01).
//!
//! Exit codes: 0 done, 1 the work ran but something failed or was found (one of several
//! outputs, one file of a batch), 2 usage or input and output errors (the project cannot be
//! read, an output cannot be written, a bad value, no PDF library). Errors go to standard
//! error, results to standard output.

/// The exit code of a command that did its work.
pub const OK: u8 = 0;
/// The exit code of a command that ran but whose work failed in part.
pub const PARTIAL: u8 = 1;
/// The exit code of a command that could not run: usage or input and output errors.
pub const USAGE: u8 = 2;

/// Why a command stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    /// A value or a combination of values is wrong, or a file cannot be read or written.
    #[error("{0}")]
    Usage(String),
    /// The work ran and failed (for example a file that does not render).
    #[error("{0}")]
    Failed(String),
}

impl CliError {
    /// A usage or input and output error.
    pub fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    /// The exit code of the error.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => USAGE,
            Self::Failed(_) => PARTIAL,
        }
    }
}

/// What a finished command prints and the exit code it ends with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    /// The result, for standard output.
    pub stdout: Vec<u8>,
    /// Notes and errors, for standard error. Empty if there is nothing to say.
    pub stderr: String,
    /// The exit code, see the module docs.
    pub code: u8,
}

impl Output {
    /// Text for standard output, exit code 0.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            stdout: text.into().into_bytes(),
            ..Self::default()
        }
    }

    /// The same output with exit code `code`.
    #[must_use]
    pub fn with_code(mut self, code: u8) -> Self {
        self.code = code;
        self
    }

    /// The same output with a note for standard error.
    #[must_use]
    pub fn with_stderr(mut self, stderr: impl Into<String>) -> Self {
        self.stderr = stderr.into();
        self
    }
}
