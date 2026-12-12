use crate::diagnostics::Finding;
use crate::services::CommandExecutor;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepairStatus {
    Applied,
    AlreadyHealthy,
    SkippedDryRun,
    RequiresReboot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairOutcome {
    pub status: RepairStatus,
    pub message: String,
    pub requires_reboot: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum RepairError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Repair not applicable: {0}")]
    NotApplicable(String),
    #[error("Requires administrator privileges")]
    RequiresAdmin,
    #[error("Requires reboot to complete")]
    RequiresReboot,
    #[error("Repair failed: {0}")]
    Failed(String),
}

pub trait Repair: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn risk(&self) -> RiskLevel;
    fn requires_admin(&self) -> bool;
    fn requires_restore_point(&self) -> bool;
    fn applies_to(&self, findings: &[Finding]) -> bool;
    fn dry_run_plan(&self, findings: &[Finding]) -> Vec<String>;
    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError>;
}

mod implementations;
pub use implementations::*;

fn has_finding_code(findings: &[Finding], prefix: &str) -> bool {
    findings.iter().any(|f| f.code.starts_with(prefix))
}

fn get_finding_codes(findings: &[Finding], prefix: &str) -> Vec<String> {
    findings
        .iter()
        .filter(|f| f.code.starts_with(prefix))
        .map(|f| f.code.clone())
        .collect()
}
