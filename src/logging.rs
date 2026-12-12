use crate::backup::BackupStats;
use crate::diagnostics::Finding;
use crate::repairs::RepairOutcome;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub timestamp: DateTime<Utc>,
    pub action: String,
    pub check_or_repair_id: Option<String>,
    pub findings_codes: Vec<String>,
    pub outcome: Option<String>,
    pub dry_run: bool,
}

lazy_static::lazy_static! {
    static ref LOG_WRITER: Mutex<Option<BufWriter<std::fs::File>>> = Mutex::new(None);
}

fn get_log_path() -> PathBuf {
    let local_app_data = std::env::var("LOCALAPPDATA")
        .unwrap_or_else(|_| std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string()));
    PathBuf::from(local_app_data)
        .join("RustWinTool")
        .join("logs")
        .join("audit.jsonl")
}

fn ensure_log_file() -> std::io::Result<BufWriter<std::fs::File>> {
    let log_path = get_log_path();
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    Ok(BufWriter::new(file))
}

pub fn log_audit(entry: AuditLogEntry) -> Result<(), std::io::Error> {
    let mut writer_guard = LOG_WRITER.lock().unwrap();

    if writer_guard.is_none() {
        *writer_guard = Some(ensure_log_file()?);
    }

    if let Some(writer) = writer_guard.as_mut() {
        let json = serde_json::to_string(&entry)?;
        writeln!(writer, "{}", json)?;
        writer.flush()?;
    }

    Ok(())
}

pub fn log_diagnostic_start(check_id: &str, dry_run: bool) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: "diagnose_start".to_string(),
        check_or_repair_id: Some(check_id.to_string()),
        findings_codes: Vec::new(),
        outcome: None,
        dry_run,
    })
}

pub fn log_diagnostic_complete(
    check_id: &str,
    findings: &[Finding],
    dry_run: bool,
) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: "diagnose_complete".to_string(),
        check_or_repair_id: Some(check_id.to_string()),
        findings_codes: findings.iter().map(|f| f.code.clone()).collect(),
        outcome: Some(format!("{} findings", findings.len())),
        dry_run,
    })
}

pub fn log_repair_plan(
    repair_id: &str,
    findings: &[Finding],
    plan: &[String],
    dry_run: bool,
) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: if dry_run {
            "repair_plan_dry_run"
        } else {
            "repair_plan"
        }
        .to_string(),
        check_or_repair_id: Some(repair_id.to_string()),
        findings_codes: findings.iter().map(|f| f.code.clone()).collect(),
        outcome: Some(plan.join("; ")),
        dry_run,
    })
}

pub fn log_repair_executed(
    repair_id: &str,
    findings: &[Finding],
    outcome: &RepairOutcome,
    dry_run: bool,
) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: if dry_run {
            "repair_executed_dry_run"
        } else {
            "repair_executed"
        }
        .to_string(),
        check_or_repair_id: Some(repair_id.to_string()),
        findings_codes: findings.iter().map(|f| f.code.clone()).collect(),
        outcome: Some(format!(
            "{:?}: {} (reboot: {})",
            outcome.status, outcome.message, outcome.requires_reboot
        )),
        dry_run,
    })
}

pub fn log_restore_point_created(success: bool) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: "restore_point".to_string(),
        check_or_repair_id: None,
        findings_codes: Vec::new(),
        outcome: Some(if success { "created" } else { "failed" }.to_string()),
        dry_run: false,
    })
}

pub fn log_backup_complete(
    drive_letter: &str,
    stats: &BackupStats,
    dry_run: bool,
) -> Result<(), std::io::Error> {
    log_audit(AuditLogEntry {
        timestamp: Utc::now(),
        action: "backup_complete".to_string(),
        check_or_repair_id: Some(format!("backup:{}", drive_letter)),
        findings_codes: Vec::new(),
        outcome: Some(format!(
            "copied={}, skipped={}, failed={}, bytes={}",
            stats.copied_files, stats.skipped_unchanged, stats.failed_files, stats.copied_bytes
        )),
        dry_run,
    })
}
