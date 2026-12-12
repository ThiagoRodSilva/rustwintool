use chrono::Utc;
use rustwintool::diagnostics::{Finding, Severity, SymptomCategory};
use rustwintool::repairs::{
    DiskChkdskScanRepair, NetworkEscalatedRepair, ReenumeratePnpDevicesRepair, Repair, RepairError,
    RepairOutcome, RepairStatus, RiskLevel, StartStoppedServicesRepair, SystemIntegrityRepair,
    all_repairs,
};
use rustwintool::services::CommandExecutor;
use rustwintool::services::test_utils::MockExecutor;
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

#[test]
fn test_start_stopped_services_applies_to_correct_findings() {
    let repair = StartStoppedServicesRepair;

    let findings = vec![
        make_finding(
            "service:stopped:wuauserv",
            SymptomCategory::Services,
            Severity::Warning,
        ),
        make_finding(
            "disk:dirty_bit:C:",
            SymptomCategory::Disk,
            Severity::Warning,
        ),
    ];

    assert!(repair.applies_to(&findings));

    let no_service_findings = vec![make_finding(
        "disk:dirty_bit:C:",
        SymptomCategory::Disk,
        Severity::Warning,
    )];
    assert!(!repair.applies_to(&no_service_findings));
}

#[test]
fn test_start_stopped_services_dry_run_plan() {
    let repair = StartStoppedServicesRepair;

    let findings = vec![
        make_finding(
            "service:stopped:wuauserv",
            SymptomCategory::Services,
            Severity::Warning,
        ),
        make_finding(
            "service:stopped:bits",
            SymptomCategory::Services,
            Severity::Warning,
        ),
    ];

    let plan = repair.dry_run_plan(&findings);
    assert_eq!(plan.len(), 2);
    assert!(plan.iter().any(|s| s.contains("Start-Service wuauserv")));
    assert!(plan.iter().any(|s| s.contains("Start-Service bits")));
}

#[test]
fn test_start_stopped_services_idempotent() {
    let repair = StartStoppedServicesRepair;

    let findings = vec![make_finding(
        "service:stopped:wuauserv",
        SymptomCategory::Services,
        Severity::Warning,
    )];

    let executor = MockExecutor::new();

    // First execution
    let outcome1 = repair
        .execute(&*executor, &findings)
        .expect("First execution should succeed");
    assert_eq!(outcome1.status, RepairStatus::Applied);

    // Second execution - should still be Applied (idempotent)
    // Note: Our mock doesn't track service state, so it will return Applied again
    // In real implementation, we'd check service status first
    let outcome2 = repair
        .execute(&*executor, &findings)
        .expect("Second execution should succeed");
    assert_eq!(outcome2.status, RepairStatus::Applied);
}

#[test]
fn test_reenumerate_pnp_applies_to_driver_errors() {
    let repair = ReenumeratePnpDevicesRepair;

    let findings = vec![make_finding(
        "driver:error:PCI\\VEN_1234",
        SymptomCategory::Drivers,
        Severity::Warning,
    )];

    assert!(repair.applies_to(&findings));

    let no_driver_findings = vec![make_finding(
        "service:stopped:wuauserv",
        SymptomCategory::Services,
        Severity::Warning,
    )];
    assert!(!repair.applies_to(&no_driver_findings));
}

#[test]
fn test_system_integrity_applies_to_dism_and_sfc() {
    let repair = SystemIntegrityRepair;

    let dism_findings = vec![make_finding(
        "dism:repairable",
        SymptomCategory::Integrity,
        Severity::Warning,
    )];
    assert!(repair.applies_to(&dism_findings));

    let sfc_findings = vec![make_finding(
        "sfc:corruption_detected",
        SymptomCategory::Integrity,
        Severity::Warning,
    )];
    assert!(repair.applies_to(&sfc_findings));

    let healthy_findings = vec![make_finding(
        "dism:healthy",
        SymptomCategory::Integrity,
        Severity::Info,
    )];
    assert!(!repair.applies_to(&healthy_findings));
}

#[test]
fn test_system_integrity_dry_run_plan() {
    let repair = SystemIntegrityRepair;

    let findings = vec![
        make_finding(
            "dism:repairable",
            SymptomCategory::Integrity,
            Severity::Warning,
        ),
        make_finding(
            "sfc:corruption_detected",
            SymptomCategory::Integrity,
            Severity::Warning,
        ),
    ];

    let plan = repair.dry_run_plan(&findings);
    assert_eq!(plan.len(), 2);
    assert!(plan[0].contains("dism /online /cleanup-image /restorehealth"));
    assert!(plan[1].contains("sfc /scannow"));
}

#[test]
fn test_network_escalated_tiered_approach() {
    let repair = NetworkEscalatedRepair;

    // DNS failure only -> flushdns
    let dns_findings = vec![make_finding(
        "network:dns_failure",
        SymptomCategory::Network,
        Severity::Warning,
    )];
    let dns_plan = repair.dry_run_plan(&dns_findings);
    assert_eq!(dns_plan.len(), 1);
    assert!(dns_plan[0].contains("ipconfig /flushdns"));

    // Socket failure -> winsock + ip reset
    let socket_findings = vec![make_finding(
        "network:socket_failure",
        SymptomCategory::Network,
        Severity::Warning,
    )];
    let socket_plan = repair.dry_run_plan(&socket_findings);
    assert_eq!(socket_plan.len(), 2);
    assert!(socket_plan[0].contains("netsh winsock reset"));
    assert!(socket_plan[1].contains("netsh int ip reset"));

    // Connectivity failure -> winsock + ip reset
    let conn_findings = vec![make_finding(
        "network:connectivity_failure",
        SymptomCategory::Network,
        Severity::Critical,
    )];
    let conn_plan = repair.dry_run_plan(&conn_findings);
    assert_eq!(conn_plan.len(), 2);
}

#[test]
fn test_disk_chkdsk_blocks_on_unhealthy() {
    let repair = DiskChkdskScanRepair;

    // Unhealthy disk -> should not apply (returns AlreadyHealthy with alert)
    let unhealthy_findings = vec![make_finding(
        "disk:unhealthy:SN123",
        SymptomCategory::Disk,
        Severity::Critical,
    )];
    assert!(!repair.applies_to(&unhealthy_findings));

    // Dirty bit only -> should apply
    let dirty_findings = vec![make_finding(
        "disk:dirty_bit:C:",
        SymptomCategory::Disk,
        Severity::Warning,
    )];
    assert!(repair.applies_to(&dirty_findings));

    // Both unhealthy and dirty -> unhealthy takes precedence (no apply)
    let both_findings = vec![
        make_finding(
            "disk:unhealthy:SN123",
            SymptomCategory::Disk,
            Severity::Critical,
        ),
        make_finding(
            "disk:dirty_bit:C:",
            SymptomCategory::Disk,
            Severity::Warning,
        ),
    ];
    assert!(!repair.applies_to(&both_findings));
}

#[test]
fn test_disk_chkdsk_dry_run_plan() {
    let repair = DiskChkdskScanRepair;

    let findings = vec![make_finding(
        "disk:dirty_bit:C:",
        SymptomCategory::Disk,
        Severity::Warning,
    )];
    let plan = repair.dry_run_plan(&findings);
    assert_eq!(plan.len(), 1);
    assert!(plan[0].contains("chkdsk C: /scan"));

    // No plan for unhealthy
    let unhealthy_findings = vec![make_finding(
        "disk:unhealthy:SN123",
        SymptomCategory::Disk,
        Severity::Critical,
    )];
    let no_plan = repair.dry_run_plan(&unhealthy_findings);
    assert!(no_plan.is_empty());
}

#[test]
fn test_all_repairs_risk_levels() {
    let repairs = all_repairs();

    let service_repair = repairs
        .iter()
        .find(|r| r.id() == "start_stopped_services")
        .unwrap();
    assert_eq!(service_repair.risk(), RiskLevel::Low);

    let pnp_repair = repairs
        .iter()
        .find(|r| r.id() == "reenumerate_pnp")
        .unwrap();
    assert_eq!(pnp_repair.risk(), RiskLevel::Low);

    let integrity_repair = repairs
        .iter()
        .find(|r| r.id() == "system_integrity")
        .unwrap();
    assert_eq!(integrity_repair.risk(), RiskLevel::Medium);

    let network_repair = repairs
        .iter()
        .find(|r| r.id() == "network_escalated")
        .unwrap();
    assert_eq!(network_repair.risk(), RiskLevel::Medium);

    let disk_repair = repairs
        .iter()
        .find(|r| r.id() == "disk_chkdsk_scan")
        .unwrap();
    assert_eq!(disk_repair.risk(), RiskLevel::Low);
}
