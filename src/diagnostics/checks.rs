use crate::diagnostics::*;
use crate::services::CommandRunner;
use chrono::{DateTime, Utc};
use regex::Regex;

lazy_static::lazy_static! {
    static ref EVENT_LOG_REGEX: Regex = Regex::new(r"(?i)(critical|error)").unwrap();
    static ref SERVICE_STATUS_REGEX: Regex = Regex::new(r"(?i)(running|stopped|parado|em\s+execu)").unwrap();
    static ref DISK_HEALTH_REGEX: Regex = Regex::new(r"(?i)(healthy|unhealthy|warning|saudável|com\s+problema)").unwrap();
    // Match "is dirty" or "está sujo" but not "is not dirty" or "não está sujo"
    static ref DIRTY_BIT_REGEX: Regex = Regex::new(r"(?i)(is\s+dirty|está\s+sujo)").unwrap();
    // More specific regexes to avoid false positives on healthy output
    static ref DISM_HEALTH_REGEX: Regex = Regex::new(r"(?i)(repairable|restaurável)").unwrap();
    static ref SFC_REGEX: Regex = Regex::new(r"(?i)(corruption|corrupt|erros\s+encontrados)").unwrap();
    static ref NETWORK_ADAPTER_REGEX: Regex = Regex::new(r"(?i)(up|down|connected|disconnected|conectado|desconectado)").unwrap();
}

pub struct EventLogCheck;

impl Check for EventLogCheck {
    fn id(&self) -> &str {
        "event_log"
    }

    fn name(&self) -> &str {
        "Verificação do Log de Eventos"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let command = r#"Get-WinEvent -LogName System,Application -MaxEvents 1000 | Where-Object {$_.Level -le 2 -and $_.TimeCreated -gt (Get-Date).AddDays(-7)} | Select-Object Id,Level,LevelDisplayName,Message,TimeCreated,LogName,ProviderName | ConvertTo-Json -Depth 3"#;

        let mut findings = Vec::new();
        let lines = run_powershell_lines(runner, command)?;

        let output = lines.join("\n");
        if output.trim().is_empty() {
            return Ok(findings);
        }

        #[derive(serde::Deserialize)]
        struct EventEntry {
            Id: i32,
            Level: i32,
            LevelDisplayName: String,
            Message: String,
            TimeCreated: String,
            LogName: String,
            ProviderName: String,
        }

        let events: Vec<EventEntry> = serde_json::from_str(&output).unwrap_or_else(|_| {
            output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
        });

        let now = Utc::now();
        let day_ago = now - chrono::Duration::days(1);
        let _week_ago = now - chrono::Duration::days(7);

        for event in events {
            let timestamp = DateTime::parse_from_rfc3339(&event.TimeCreated)
                .or_else(|_| DateTime::parse_from_str(&event.TimeCreated, "%Y-%m-%dT%H:%M:%S%.f%z"))
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(now);

            let severity = match event.Level {
                1 => Severity::Critical,
                2 => Severity::Warning,
                _ => Severity::Info,
            };

            let code = if timestamp > day_ago {
                format!("event:error:recent:{}", event.Id)
            } else {
                format!("event:error:{}", event.Id)
            };

            findings.push(Finding {
                code,
                category: SymptomCategory::EventLog,
                severity,
                message: format!("[{}] {}: {}", event.LogName, event.ProviderName, event.Message.chars().take(200).collect::<String>()),
                timestamp,
                source: self.id().to_string(),
            });
        }

        Ok(findings)
    }
}

pub struct DiskHealthCheck;

impl Check for DiskHealthCheck {
    fn id(&self) -> &str {
        "disk_health"
    }

    fn name(&self) -> &str {
        "Verificação de Saúde do Disco"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let mut findings = Vec::new();

        // Get-PhysicalDisk
        let disk_command = r#"Get-PhysicalDisk | Select-Object FriendlyName,HealthStatus,OperationalStatus,SerialNumber,Size | ConvertTo-Json -Depth 3"#;
        let disk_lines = run_powershell_lines(runner, disk_command)?;
        let disk_output = disk_lines.join("\n");

        if !disk_output.trim().is_empty() {
            #[derive(serde::Deserialize)]
            struct DiskEntry {
                FriendlyName: String,
                HealthStatus: String,
                OperationalStatus: String,
                SerialNumber: String,
                Size: u64,
            }

            let disks: Vec<DiskEntry> = serde_json::from_str(&disk_output).unwrap_or_else(|_| {
                disk_output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
            });

            for disk in disks {
                let is_healthy = DISK_HEALTH_REGEX.is_match(&disk.HealthStatus) && 
                                 DISK_HEALTH_REGEX.is_match(&disk.OperationalStatus) &&
                                 disk.HealthStatus.to_lowercase().contains("healthy");

                if !is_healthy {
                    findings.push(Finding {
                        code: format!("disk:unhealthy:{}", disk.SerialNumber),
                        category: SymptomCategory::Disk,
                        severity: Severity::Critical,
                        message: format!("Disco {} ({}) - Health: {}, Operational: {}", 
                            disk.FriendlyName, disk.SerialNumber, disk.HealthStatus, disk.OperationalStatus),
                        timestamp: Utc::now(),
                        source: self.id().to_string(),
                    });
                }
            }
        }

        // Get-StorageReliabilityCounter
        let reliability_command = r#"Get-StorageReliabilityCounter | Select-Object DeviceId,ReadErrorsTotal,WriteErrorsTotal,FlushErrorsTotal | ConvertTo-Json -Depth 3"#;
        let reliability_lines = run_powershell_lines(runner, reliability_command)?;
        let reliability_output = reliability_lines.join("\n");

        if !reliability_output.trim().is_empty() {
            #[derive(serde::Deserialize)]
            struct ReliabilityEntry {
                DeviceId: String,
                ReadErrorsTotal: u64,
                WriteErrorsTotal: u64,
                FlushErrorsTotal: u64,
            }

            let counters: Vec<ReliabilityEntry> = serde_json::from_str(&reliability_output).unwrap_or_else(|_| {
                reliability_output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
            });

            for counter in counters {
                if counter.ReadErrorsTotal > 0 || counter.WriteErrorsTotal > 0 || counter.FlushErrorsTotal > 0 {
                    findings.push(Finding {
                        code: format!("disk:reliability_errors:{}", counter.DeviceId),
                        category: SymptomCategory::Disk,
                        severity: Severity::Warning,
                        message: format!("Erros de confiabilidade no disco {}: Leitura={}, Escrita={}, Flush={}", 
                            counter.DeviceId, counter.ReadErrorsTotal, counter.WriteErrorsTotal, counter.FlushErrorsTotal),
                        timestamp: Utc::now(),
                        source: self.id().to_string(),
                    });
                }
            }
        }

        // fsutil dirty query C:
        let dirty_command = "fsutil dirty query C:";
        let dirty_lines = run_powershell_lines(runner, dirty_command)?;
        let dirty_output = dirty_lines.join("\n");

        if DIRTY_BIT_REGEX.is_match(&dirty_output) {
            findings.push(Finding {
                code: "disk:dirty_bit:C:".to_string(),
                category: SymptomCategory::Disk,
                severity: Severity::Warning,
                message: "Bit sujo (dirty bit) detectado em C:".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        Ok(findings)
    }
}

pub struct StoppedServicesCheck;

impl Check for StoppedServicesCheck {
    fn id(&self) -> &str {
        "stopped_services"
    }

    fn name(&self) -> &str {
        "Verificação de Serviços Parados"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let command = r#"Get-Service wuauserv,bits,cryptsvc,Dnscache,Dhcp,EventLog | Where-Object {$_.StartType -eq 'Automatic' -and $_.Status -ne 'Running'} | Select-Object Name,DisplayName,Status,StartType | ConvertTo-Json -Depth 3"#;

        let mut findings = Vec::new();
        let lines = run_powershell_lines(runner, command)?;
        let output = lines.join("\n");

        if output.trim().is_empty() {
            return Ok(findings);
        }

        #[derive(serde::Deserialize)]
        struct ServiceEntry {
            Name: String,
            DisplayName: String,
            Status: String,
            StartType: String,
        }

        let services: Vec<ServiceEntry> = serde_json::from_str(&output).unwrap_or_else(|_| {
            output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
        });

        for service in services {
            let is_stopped = SERVICE_STATUS_REGEX.is_match(&service.Status) && 
                             (service.Status.to_lowercase().contains("stopped") || 
                              service.Status.to_lowercase().contains("parado"));

            if is_stopped {
                findings.push(Finding {
                    code: format!("service:stopped:{}", service.Name),
                    category: SymptomCategory::Services,
                    severity: Severity::Warning,
                    message: format!("Serviço {} ({}) está parado (inicialização automática)", service.DisplayName, service.Name),
                    timestamp: Utc::now(),
                    source: self.id().to_string(),
                });
            }
        }

        Ok(findings)
    }
}

pub struct DriverErrorCheck;

impl Check for DriverErrorCheck {
    fn id(&self) -> &str {
        "driver_errors"
    }

    fn name(&self) -> &str {
        "Verificação de Erros de Driver"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let command = r#"Get-PnpDevice -Status Error | Select-Object FriendlyName,InstanceId,Status,Class | ConvertTo-Json -Depth 3"#;

        let mut findings = Vec::new();
        let lines = run_powershell_lines(runner, command)?;
        let output = lines.join("\n");

        if output.trim().is_empty() {
            return Ok(findings);
        }

        #[derive(serde::Deserialize)]
        struct DeviceEntry {
            FriendlyName: String,
            InstanceId: String,
            Status: String,
            Class: String,
        }

        let devices: Vec<DeviceEntry> = serde_json::from_str(&output).unwrap_or_else(|_| {
            output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
        });

        for device in devices {
            findings.push(Finding {
                code: format!("driver:error:{}", device.InstanceId),
                category: SymptomCategory::Drivers,
                severity: Severity::Warning,
                message: format!("Dispositivo com erro: {} ({}) - Classe: {}", device.FriendlyName, device.InstanceId, device.Class),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        Ok(findings)
    }
}

pub struct SystemIntegrityCheck;

impl Check for SystemIntegrityCheck {
    fn id(&self) -> &str {
        "system_integrity"
    }

    fn name(&self) -> &str {
        "Verificação de Integridade do Sistema"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let mut findings = Vec::new();

        // DISM checkhealth
        let dism_command = "dism /online /cleanup-image /checkhealth";
        let dism_lines = run_powershell_lines(runner, dism_command)?;
        let dism_output = dism_lines.join("\n");

        let dism_repairable = DISM_HEALTH_REGEX.is_match(&dism_output);
        let dism_healthy = dism_output.to_lowercase().contains("no component store corruption detected") ||
                          dism_output.to_lowercase().contains("não foi detectada corrupção") ||
                          dism_output.to_lowercase().contains("the component store is healthy");

        if dism_repairable {
            findings.push(Finding {
                code: "dism:repairable".to_string(),
                category: SymptomCategory::Integrity,
                severity: Severity::Warning,
                message: "DISM detectou corrupção reparável no component store".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        } else if !dism_healthy && !dism_output.trim().is_empty() {
            findings.push(Finding {
                code: "dism:unknown".to_string(),
                category: SymptomCategory::Integrity,
                severity: Severity::Info,
                message: format!("DISM checkhealth resultado: {}", dism_output.lines().next().unwrap_or("")),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        // SFC verifyonly
        let sfc_command = "sfc /verifyonly";
        let sfc_lines = run_powershell_lines(runner, sfc_command)?;
        let sfc_output = sfc_lines.join("\n");

        let sfc_corruption = SFC_REGEX.is_match(&sfc_output);
        let sfc_healthy = sfc_output.to_lowercase().contains("no integrity violations") ||
                         sfc_output.to_lowercase().contains("nenhuma violação de integridade") ||
                         sfc_output.to_lowercase().contains("windows resource protection did not find any integrity violations");

        if sfc_corruption && !sfc_healthy {
            findings.push(Finding {
                code: "sfc:corruption_detected".to_string(),
                category: SymptomCategory::Integrity,
                severity: Severity::Warning,
                message: "SFC detectou corrupção de arquivos do sistema".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        } else if !sfc_healthy && !sfc_output.trim().is_empty() {
            findings.push(Finding {
                code: "sfc:unknown".to_string(),
                category: SymptomCategory::Integrity,
                severity: Severity::Info,
                message: format!("SFC verifyonly resultado: {}", sfc_output.lines().next().unwrap_or("")),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        Ok(findings)
    }
}

pub struct NetworkHealthCheck;

impl Check for NetworkHealthCheck {
    fn id(&self) -> &str {
        "network_health"
    }

    fn name(&self) -> &str {
        "Verificação de Saúde da Rede"
    }

    fn run(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let mut findings = Vec::new();

        // Get-NetAdapter
        let adapter_command = r#"Get-NetAdapter | Select-Object Name,InterfaceDescription,Status,LinkSpeed | ConvertTo-Json -Depth 3"#;
        let adapter_lines = run_powershell_lines(runner, adapter_command)?;
        let adapter_output = adapter_lines.join("\n");

        if !adapter_output.trim().is_empty() {
            #[derive(serde::Deserialize)]
            struct AdapterEntry {
                Name: String,
                InterfaceDescription: String,
                Status: String,
                LinkSpeed: String,
            }

            let adapters: Vec<AdapterEntry> = serde_json::from_str(&adapter_output).unwrap_or_else(|_| {
                adapter_output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
            });

            for adapter in adapters {
                let status_lower = adapter.Status.to_lowercase();
                // Check for exact status values to avoid substring issues (e.g., "Disconnected" contains "connected")
                let is_up = status_lower == "up" 
                    || status_lower == "connected" 
                    || status_lower == "conectado"
                    || status_lower == "enabled"
                    || status_lower == "habilitado";

                if !is_up {
                    findings.push(Finding {
                        code: format!("network:adapter_down:{}", adapter.Name),
                        category: SymptomCategory::Network,
                        severity: Severity::Warning,
                        message: format!("Adaptador de rede {} ({}) está down", adapter.Name, adapter.InterfaceDescription),
                        timestamp: Utc::now(),
                        source: self.id().to_string(),
                    });
                }
            }
        }

        // Resolve-DnsName
        let dns_command = "Resolve-DnsName example.com -ErrorAction SilentlyContinue";
        let dns_lines = run_powershell_lines(runner, dns_command)?;
        let dns_output = dns_lines.join("\n");

        let dns_failed = dns_output.trim().is_empty() || 
                        dns_output.to_lowercase().contains("error") ||
                        dns_output.to_lowercase().contains("erro") ||
                        dns_output.to_lowercase().contains("failed");

        if dns_failed {
            findings.push(Finding {
                code: "network:dns_failure".to_string(),
                category: SymptomCategory::Network,
                severity: Severity::Warning,
                message: "Falha na resolução DNS (example.com)".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        // Test-NetConnection
        let tnc_command = "Test-NetConnection -ComputerName 8.8.8.8 -Port 53 -InformationLevel Quiet";
        let tnc_lines = run_powershell_lines(runner, tnc_command)?;
        let tnc_output = tnc_lines.join("\n");

        let connectivity_failed = tnc_output.trim().to_lowercase() == "false" ||
                                 tnc_output.to_lowercase().contains("error") ||
                                 tnc_output.to_lowercase().contains("erro") ||
                                 tnc_output.to_lowercase().contains("failed");

        if connectivity_failed {
            findings.push(Finding {
                code: "network:connectivity_failure".to_string(),
                category: SymptomCategory::Network,
                severity: Severity::Critical,
                message: "Falha de conectividade TCP (8.8.8.8:53)".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        // Test socket (winsock)
        let socket_command = "Test-NetConnection -ComputerName localhost -Port 135 -InformationLevel Quiet";
        let socket_lines = run_powershell_lines(runner, socket_command)?;
        let socket_output = socket_lines.join("\n");

        let socket_failed = socket_output.trim().to_lowercase() == "false" ||
                           socket_output.to_lowercase().contains("error") ||
                           socket_output.to_lowercase().contains("erro") ||
                           socket_output.to_lowercase().contains("failed");

        if socket_failed {
            findings.push(Finding {
                code: "network:socket_failure".to_string(),
                category: SymptomCategory::Network,
                severity: Severity::Warning,
                message: "Falha no socket local (Winsock)".to_string(),
                timestamp: Utc::now(),
                source: self.id().to_string(),
            });
        }

        Ok(findings)
    }
}

pub fn all_checks() -> Vec<Box<dyn Check>> {
    vec![
        Box::new(EventLogCheck),
        Box::new(DiskHealthCheck),
        Box::new(StoppedServicesCheck),
        Box::new(DriverErrorCheck),
        Box::new(SystemIntegrityCheck),
        Box::new(NetworkHealthCheck),
    ]
}