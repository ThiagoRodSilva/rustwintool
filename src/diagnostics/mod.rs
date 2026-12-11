use crate::services::CommandRunner;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymptomCategory {
    EventLog,
    Disk,
    Services,
    Drivers,
    Integrity,
    Network,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub category: SymptomCategory,
    pub severity: Severity,
    pub message: String,
    pub timestamp: DateTime<Utc>,
    pub source: String,
}

#[derive(Debug, thiserror::Error)]
pub enum DiagnosticError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Command timed out")]
    Timeout,
    #[error("Access denied")]
    AccessDenied,
}

pub type DiagnosticResult = Result<Vec<Finding>, DiagnosticError>;

pub trait Check: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult;
}

mod checks;
pub use checks::*;

fn run_powershell_json<T>(runner: &dyn CommandRunner, command: &str) -> Result<Vec<T>, DiagnosticError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    let mut output = String::new();
    let result = runner.run_captured(command, 60, &mut |line| {
        output.push_str(line);
        output.push('\n');
    })?;

    if result.exit_code != 0 {
        return Err(DiagnosticError::Parse(format!(
            "Command failed with exit code {}: {}",
            result.exit_code, result.stderr
        )));
    }

    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    serde_json::from_str(trimmed).map_err(|e| DiagnosticError::Parse(format!("JSON parse error: {}", e)))
}

fn run_powershell_lines(runner: &dyn CommandRunner, command: &str) -> Result<Vec<String>, DiagnosticError> {
    let mut lines = Vec::new();
    let _result = runner.run_captured(command, 60, &mut |line| {
        lines.push(line.to_string());
    })?;

    // Don't treat non-zero exit codes as errors - we handle output parsing in the checks
    // Only propagate actual I/O errors from run_captured
    Ok(lines)
}