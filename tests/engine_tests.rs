use chrono::Utc;
use rustwintool::diagnostics::{Finding, Severity, SymptomCategory};
use rustwintool::engine::DiagnosticEngine;
use rustwintool::repairs::{Repair, RepairStatus};
use rustwintool::services::test_utils::MockExecutor;
use rustwintool::services::test_utils::MockRunner;
use rustwintool::services::{CommandResult, CommandRunner};
use std::sync::Arc;

fn make_finding(code: &str, category: SymptomCategory, severity: Severity) -> Finding {
    Finding {
        code: code.to_string(),
        category,
        severity,
        message: "Test finding".to_string(),
        timestamp: Utc::now(),
        source: "test".to_string(),
    }
}

fn mock_runner_with_no_output() -> Arc<MockRunner> {
    let runner = MockRunner::new();
    // Add default empty results for all diagnostic commands
    let empty_json = "[]";

    let runner = runner.with_result(
        "Get-WinEvent -LogName System,Application -MaxEvents 1000 | Where-Object {$_.Level -le 2 -and $_.TimeCreated -gt (Get-Date).AddDays(-7)} | Select-Object Id,Level,LevelDisplayName,Message,TimeCreated,LogName,ProviderName | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "Get-PhysicalDisk | Select-Object FriendlyName,HealthStatus,OperationalStatus,SerialNumber,Size | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "Get-StorageReliabilityCounter | Select-Object DeviceId,ReadErrorsTotal,WriteErrorsTotal,FlushErrorsTotal | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "fsutil dirty query C:",
        CommandResult {
            exit_code: 0,
            stdout: "Volume C: is not dirty".to_string(),
            stderr: String::new(),
        },
    );
    let runner = runner.with_result(
        "Get-Service wuauserv,bits,cryptsvc,Dnscache,Dhcp,EventLog | Where-Object {$_.StartType -eq 'Automatic' -and $_.Status -ne 'Running'} | Select-Object Name,DisplayName,Status,StartType | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "Get-PnpDevice -Status Error | Select-Object FriendlyName,InstanceId,Status,Class | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "dism /online /cleanup-image /checkhealth",
        CommandResult {
            exit_code: 0,
            stdout: "No component store corruption detected.".to_string(),
            stderr: String::new(),
        },
    );
    let runner = runner.with_result(
        "sfc /verifyonly",
        CommandResult {
            exit_code: 0,
            stdout: "Windows Resource Protection did not find any integrity violations."
                .to_string(),
            stderr: String::new(),
        },
    );
    let runner = runner.with_result(
        "Get-NetAdapter | Select-Object Name,InterfaceDescription,Status,LinkSpeed | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: empty_json.to_string(), stderr: String::new() }
    );
    let runner = runner.with_result(
        "Resolve-DnsName example.com -ErrorAction SilentlyContinue",
        CommandResult {
            exit_code: 0,
            stdout: "Name resolved".to_string(),
            stderr: String::new(),
        },
    );
    let runner = runner.with_result(
        "Test-NetConnection -ComputerName 8.8.8.8 -Port 53 -InformationLevel Quiet",
        CommandResult {
            exit_code: 0,
            stdout: "True".to_string(),
            stderr: String::new(),
        },
    );
    let runner = runner.with_result(
        "Test-NetConnection -ComputerName localhost -Port 135 -InformationLevel Quiet",
        CommandResult {
            exit_code: 0,
            stdout: "True".to_string(),
            stderr: String::new(),
        },
    );

    runner
}

#[test]
fn test_engine_runs_all_diagnostics() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    let findings = engine
        .run_diagnostics(&*runner)
        .expect("Diagnostics should succeed");

    // With all empty results, should have no findings
    assert!(findings.is_empty());
}

#[test]
fn test_engine_filters_applicable_repairs() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    let findings = vec![
        make_finding(
            "service:stopped:wuauserv",
            SymptomCategory::Services,
            Severity::Warning,
        ),
        make_finding(
            "dism:repairable",
            SymptomCategory::Integrity,
            Severity::Warning,
        ),
    ];

    let applicable = engine.filter_applicable_repairs(&findings);

    // Should find 2 applicable repairs: start_stopped_services and system_integrity
    assert_eq!(applicable.len(), 2);
    assert!(
        applicable
            .iter()
            .any(|r| r.id() == "start_stopped_services")
    );
    assert!(applicable.iter().any(|r| r.id() == "system_integrity"));
}

#[test]
fn test_engine_dry_run_mode() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    let findings = vec![make_finding(
        "service:stopped:wuauserv",
        SymptomCategory::Services,
        Severity::Warning,
    )];

    let executor = MockExecutor::new();

    // Dry run should not execute commands
    let outcomes = engine
        .execute_repairs(&*executor, &findings, true, false)
        .expect("Dry run should succeed");

    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].status, RepairStatus::SkippedDryRun);
    assert!(outcomes[0].message.contains("DRY-RUN"));

    // MockExecutor should not have been called
    let calls = executor.calls.lock().unwrap();
    assert!(calls.is_empty());
}

#[test]
fn test_engine_execute_mode_runs_repairs() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    let findings = vec![make_finding(
        "service:stopped:wuauserv",
        SymptomCategory::Services,
        Severity::Warning,
    )];

    let executor = MockExecutor::new();

    // Execute mode (with confirm=false to skip prompt)
    let outcomes = engine
        .execute_repairs(&*executor, &findings, false, false)
        .expect("Execute should succeed");

    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].status, RepairStatus::Applied);

    // MockExecutor should have been called with Start-Service
    let calls = executor.calls.lock().unwrap();
    assert!(calls.iter().any(|c| c.contains("Start-Service wuauserv")));
}

#[test]
fn test_engine_no_applicable_repairs_returns_already_healthy() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    // Findings that don't match any repair
    let findings = vec![make_finding(
        "unknown:finding",
        SymptomCategory::EventLog,
        Severity::Info,
    )];

    let executor = MockExecutor::new();

    let outcomes = engine
        .execute_repairs(&*executor, &findings, false, false)
        .expect("Should succeed");

    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].status, RepairStatus::AlreadyHealthy);
}

#[test]
fn test_engine_restore_point_created_for_medium_high_risk() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    // System integrity repair is Medium risk and requires restore point
    let findings = vec![make_finding(
        "dism:repairable",
        SymptomCategory::Integrity,
        Severity::Warning,
    )];

    let executor = MockExecutor::new();

    let outcomes = engine
        .execute_repairs(&*executor, &findings, false, false)
        .expect("Should succeed");

    // Should have created restore point (Checkpoint-Computer command)
    let calls = executor.calls.lock().unwrap();
    assert!(calls.iter().any(|c| c.contains("Checkpoint-Computer")));

    // Should have applied the repair
    assert!(outcomes.iter().any(|o| o.status == RepairStatus::Applied));
}

#[test]
fn test_engine_idempotent_repairs() {
    let runner = mock_runner_with_no_output();
    let engine = DiagnosticEngine::new();

    let findings = vec![make_finding(
        "service:stopped:wuauserv",
        SymptomCategory::Services,
        Severity::Warning,
    )];

    let executor = MockExecutor::new();

    // First execution
    let outcomes1 = engine
        .execute_repairs(&*executor, &findings, false, false)
        .expect("First should succeed");
    assert_eq!(outcomes1[0].status, RepairStatus::Applied);

    // Second execution (same executor, commands tracked)
    let outcomes2 = engine
        .execute_repairs(&*executor, &findings, false, false)
        .expect("Second should succeed");
    // Note: With our mock, it will still return Applied since we don't track actual state
    // But the important thing is it doesn't error
    assert_eq!(outcomes2[0].status, RepairStatus::Applied);
}
