use rustwintool::diagnostics::{
    Check, DiagnosticError, DiagnosticResult, DiskHealthCheck, DriverErrorCheck, EventLogCheck,
    Finding, NetworkHealthCheck, Severity, StoppedServicesCheck, SymptomCategory,
    SystemIntegrityCheck,
};
use rustwintool::services::test_utils::MockRunner;
use rustwintool::services::{CommandResult, CommandRunner};
use std::sync::Arc;

fn mock_runner_with_output(
    command: &str,
    stdout: &str,
    stderr: &str,
    exit_code: i32,
) -> Arc<MockRunner> {
    let runner = MockRunner::new();
    let result = CommandResult {
        exit_code,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    };
    runner.with_result(command, result)
}

#[test]
fn test_event_log_check_parses_critical_events() {
    // Use recent timestamps (within last day) to test the "recent" classification
    let recent_time = chrono::Utc::now() - chrono::Duration::hours(12);
    let recent_time_str = recent_time.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();

    let older_time = chrono::Utc::now() - chrono::Duration::days(3);
    let older_time_str = older_time.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();

    let json_output = format!(
        r#"[
        {{
            "Id": 1001,
            "Level": 1,
            "LevelDisplayName": "Critical",
            "Message": "System crash",
            "TimeCreated": "{}",
            "LogName": "System",
            "ProviderName": "Kernel-Power"
        }},
        {{
            "Id": 2002,
            "Level": 2,
            "LevelDisplayName": "Error",
            "Message": "Driver failed to load",
            "TimeCreated": "{}",
            "LogName": "System",
            "ProviderName": "Service Control Manager"
        }}
    ]"#,
        recent_time_str, older_time_str
    );

    let runner = mock_runner_with_output(
        "Get-WinEvent -LogName System,Application -MaxEvents 1000 | Where-Object {$_.Level -le 2 -and $_.TimeCreated -gt (Get-Date).AddDays(-7)} | Select-Object Id,Level,LevelDisplayName,Message,TimeCreated,LogName,ProviderName | ConvertTo-Json -Depth 3",
        &json_output,
        "",
        0,
    );

    let check = EventLogCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert_eq!(findings.len(), 2);

    let critical = findings
        .iter()
        .find(|f| f.severity == Severity::Critical)
        .expect("Should have critical finding");
    assert!(critical.code.starts_with("event:error:recent:"));
    assert!(critical.message.contains("Kernel-Power"));

    let error = findings
        .iter()
        .find(|f| f.severity == Severity::Warning)
        .expect("Should have warning finding");
    assert!(error.code.starts_with("event:error:"));
    assert!(error.message.contains("Service Control Manager"));
}

#[test]
fn test_disk_health_check_detects_unhealthy() {
    let disk_json = r#"[
        {
            "FriendlyName": "SSD 1TB",
            "HealthStatus": "Unhealthy",
            "OperationalStatus": "Degraded",
            "SerialNumber": "SN123456",
            "Size": 1000000000000
        }
    ]"#;

    let reliability_json = r#"[
        {
            "DeviceId": "\\\\?\\scsi#disk&ven_samsung#0001",
            "ReadErrorsTotal": 5,
            "WriteErrorsTotal": 0,
            "FlushErrorsTotal": 0
        }
    ]"#;

    let runner = MockRunner::new();
    runner.with_result(
        "Get-PhysicalDisk | Select-Object FriendlyName,HealthStatus,OperationalStatus,SerialNumber,Size | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: disk_json.to_string(), stderr: String::new() }
    );
    runner.with_result(
        "Get-StorageReliabilityCounter | Select-Object DeviceId,ReadErrorsTotal,WriteErrorsTotal,FlushErrorsTotal | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: reliability_json.to_string(), stderr: String::new() }
    );
    runner.with_result(
        "fsutil dirty query C:",
        CommandResult {
            exit_code: 0,
            stdout: "Volume C: is dirty".to_string(),
            stderr: String::new(),
        },
    );

    let check = DiskHealthCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert!(
        findings
            .iter()
            .any(|f| f.code.starts_with("disk:unhealthy:"))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.code.starts_with("disk:reliability_errors:"))
    );
    assert!(findings.iter().any(|f| f.code == "disk:dirty_bit:C:"));
}

#[test]
fn test_stopped_services_check_detects_stopped() {
    let json_output = r#"[
        {
            "Name": "wuauserv",
            "DisplayName": "Windows Update",
            "Status": "Stopped",
            "StartType": "Automatic"
        },
        {
            "Name": "bits",
            "DisplayName": "Background Intelligent Transfer Service",
            "Status": "Stopped",
            "StartType": "Automatic"
        }
    ]"#;

    let runner = mock_runner_with_output(
        "Get-Service wuauserv,bits,cryptsvc,Dnscache,Dhcp,EventLog | Where-Object {$_.StartType -eq 'Automatic' -and $_.Status -ne 'Running'} | Select-Object Name,DisplayName,Status,StartType | ConvertTo-Json -Depth 3",
        json_output,
        "",
        0,
    );

    let check = StoppedServicesCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .any(|f| f.code == "service:stopped:wuauserv")
    );
    assert!(findings.iter().any(|f| f.code == "service:stopped:bits"));
}

#[test]
fn test_driver_error_check_detects_errors() {
    let json_output = r#"[
        {
            "FriendlyName": "Unknown Device",
            "InstanceId": "PCI\\VEN_1234&DEV_5678",
            "Status": "Error",
            "Class": "Unknown"
        }
    ]"#;

    let runner = mock_runner_with_output(
        "Get-PnpDevice -Status Error | Select-Object FriendlyName,InstanceId,Status,Class | ConvertTo-Json -Depth 3",
        json_output,
        "",
        0,
    );

    let check = DriverErrorCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert_eq!(findings.len(), 1);
    assert!(findings[0].code.starts_with("driver:error:"));
    assert!(findings[0].message.contains("Unknown Device"));
}

#[test]
fn test_system_integrity_check_detects_dism_repairable() {
    let dism_output = "The component store is repairable.\nThe operation completed successfully.";
    let sfc_output =
        "Windows Resource Protection found corrupt files but was unable to fix some of them.";

    let runner = MockRunner::new();
    runner.with_result(
        "dism /online /cleanup-image /checkhealth",
        CommandResult {
            exit_code: 0,
            stdout: dism_output.to_string(),
            stderr: String::new(),
        },
    );
    runner.with_result(
        "sfc /verifyonly",
        CommandResult {
            exit_code: 0,
            stdout: sfc_output.to_string(),
            stderr: String::new(),
        },
    );

    let check = SystemIntegrityCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert!(findings.iter().any(|f| f.code == "dism:repairable"));
    assert!(findings.iter().any(|f| f.code == "sfc:corruption_detected"));
}

#[test]
fn test_network_health_check_detects_failures() {
    let adapter_json = r#"[
        {
            "Name": "Ethernet",
            "InterfaceDescription": "Intel Ethernet",
            "Status": "Disconnected",
            "LinkSpeed": "1 Gbps"
        }
    ]"#;

    let runner = MockRunner::new();
    runner.with_result(
        "Get-NetAdapter | Select-Object Name,InterfaceDescription,Status,LinkSpeed | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: adapter_json.to_string(), stderr: String::new() }
    );
    runner.with_result(
        "Resolve-DnsName example.com -ErrorAction SilentlyContinue",
        CommandResult {
            exit_code: 1,
            stdout: String::new(),
            stderr: "Error".to_string(),
        },
    );
    runner.with_result(
        "Test-NetConnection -ComputerName 8.8.8.8 -Port 53 -InformationLevel Quiet",
        CommandResult {
            exit_code: 0,
            stdout: "False".to_string(),
            stderr: String::new(),
        },
    );
    runner.with_result(
        "Test-NetConnection -ComputerName localhost -Port 135 -InformationLevel Quiet",
        CommandResult {
            exit_code: 0,
            stdout: "False".to_string(),
            stderr: String::new(),
        },
    );

    let check = NetworkHealthCheck;
    let findings = check.run(&*runner).expect("Check should succeed");

    assert!(
        findings
            .iter()
            .any(|f| f.code.starts_with("network:adapter_down:"))
    );
    assert!(findings.iter().any(|f| f.code == "network:dns_failure"));
    assert!(
        findings
            .iter()
            .any(|f| f.code == "network:connectivity_failure")
    );
    assert!(findings.iter().any(|f| f.code == "network:socket_failure"));
}
