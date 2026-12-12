use crate::diagnostics::Finding;
use crate::repairs::*;
use crate::services::{CommandExecutor, seq_execute};

pub struct StartStoppedServicesRepair;

impl Repair for StartStoppedServicesRepair {
    fn id(&self) -> &str {
        "start_stopped_services"
    }

    fn name(&self) -> &str {
        "Iniciar Serviços Parados"
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Low
    }

    fn requires_admin(&self) -> bool {
        true
    }

    fn requires_restore_point(&self) -> bool {
        false
    }

    fn applies_to(&self, findings: &[Finding]) -> bool {
        has_finding_code(findings, "service:stopped:")
    }

    fn dry_run_plan(&self, findings: &[Finding]) -> Vec<String> {
        let services = get_finding_codes(findings, "service:stopped:");
        services
            .iter()
            .map(|code| {
                format!(
                    "Start-Service {}",
                    code.strip_prefix("service:stopped:").unwrap()
                )
            })
            .collect()
    }

    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError> {
        let services = get_finding_codes(findings, "service:stopped:");

        if services.is_empty() {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Nenhum serviço parado para iniciar".to_string(),
                requires_reboot: false,
            });
        }

        let commands: Vec<String> = services
            .iter()
            .map(|code| {
                format!(
                    "Start-Service {}",
                    code.strip_prefix("service:stopped:").unwrap()
                )
            })
            .collect();

        let cmd_refs: Vec<&str> = commands.iter().map(|s| s.as_str()).collect();
        seq_execute(executor, cmd_refs)?;

        Ok(RepairOutcome {
            status: RepairStatus::Applied,
            message: format!("Serviços iniciados: {}", services.join(", ")),
            requires_reboot: false,
        })
    }
}

pub struct ReenumeratePnpDevicesRepair;

impl Repair for ReenumeratePnpDevicesRepair {
    fn id(&self) -> &str {
        "reenumerate_pnp"
    }

    fn name(&self) -> &str {
        "Reenumerar Dispositivos PnP"
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Low
    }

    fn requires_admin(&self) -> bool {
        true
    }

    fn requires_restore_point(&self) -> bool {
        false
    }

    fn applies_to(&self, findings: &[Finding]) -> bool {
        has_finding_code(findings, "driver:error:")
    }

    fn dry_run_plan(&self, _findings: &[Finding]) -> Vec<String> {
        vec!["pnputil /scan-devices".to_string()]
    }

    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError> {
        if !self.applies_to(findings) {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Nenhum dispositivo com erro para reenumerar".to_string(),
                requires_reboot: false,
            });
        }

        executor.execute("pnputil /scan-devices")?;

        Ok(RepairOutcome {
            status: RepairStatus::Applied,
            message: "Dispositivos PnP reenumerados".to_string(),
            requires_reboot: false,
        })
    }
}

pub struct SystemIntegrityRepair;

impl Repair for SystemIntegrityRepair {
    fn id(&self) -> &str {
        "system_integrity"
    }

    fn name(&self) -> &str {
        "Reparar Integridade do Sistema"
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Medium
    }

    fn requires_admin(&self) -> bool {
        true
    }

    fn requires_restore_point(&self) -> bool {
        true
    }

    fn applies_to(&self, findings: &[Finding]) -> bool {
        has_finding_code(findings, "dism:repairable")
            || has_finding_code(findings, "sfc:corruption_detected")
    }

    fn dry_run_plan(&self, findings: &[Finding]) -> Vec<String> {
        let mut plan = Vec::new();
        if has_finding_code(findings, "dism:repairable") {
            plan.push("dism /online /cleanup-image /restorehealth".to_string());
        }
        if has_finding_code(findings, "sfc:corruption_detected")
            || has_finding_code(findings, "dism:repairable")
        {
            plan.push("sfc /scannow".to_string());
        }
        plan
    }

    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError> {
        if !self.applies_to(findings) {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Integridade do sistema já está saudável".to_string(),
                requires_reboot: false,
            });
        }

        let mut commands = Vec::new();
        let mut requires_reboot = false;

        if has_finding_code(findings, "dism:repairable") {
            commands.push("dism /online /cleanup-image /restorehealth");
        }

        if has_finding_code(findings, "sfc:corruption_detected")
            || has_finding_code(findings, "dism:repairable")
        {
            commands.push("sfc /scannow");
            requires_reboot = true;
        }

        let cmd_refs: Vec<&str> = commands.to_vec();
        seq_execute(executor, cmd_refs)?;

        Ok(RepairOutcome {
            status: RepairStatus::Applied,
            message: "Integridade do sistema reparada (DISM + SFC)".to_string(),
            requires_reboot,
        })
    }
}

pub struct NetworkEscalatedRepair;

impl Repair for NetworkEscalatedRepair {
    fn id(&self) -> &str {
        "network_escalated"
    }

    fn name(&self) -> &str {
        "Reparo Escalonado de Rede"
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Medium
    }

    fn requires_admin(&self) -> bool {
        true
    }

    fn requires_restore_point(&self) -> bool {
        true
    }

    fn applies_to(&self, findings: &[Finding]) -> bool {
        has_finding_code(findings, "network:dns_failure")
            || has_finding_code(findings, "network:socket_failure")
            || has_finding_code(findings, "network:connectivity_failure")
            || has_finding_code(findings, "network:adapter_down:")
    }

    fn dry_run_plan(&self, findings: &[Finding]) -> Vec<String> {
        let mut plan = Vec::new();

        if has_finding_code(findings, "network:dns_failure") {
            plan.push("ipconfig /flushdns".to_string());
        }

        if has_finding_code(findings, "network:socket_failure")
            || has_finding_code(findings, "network:connectivity_failure")
        {
            plan.push("netsh winsock reset".to_string());
            plan.push("netsh int ip reset".to_string());
        }

        plan
    }

    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError> {
        if !self.applies_to(findings) {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Rede já está saudável".to_string(),
                requires_reboot: false,
            });
        }

        let mut commands = Vec::new();
        let mut requires_reboot = false;

        if has_finding_code(findings, "network:dns_failure") {
            commands.push("ipconfig /flushdns");
        }

        if has_finding_code(findings, "network:socket_failure")
            || has_finding_code(findings, "network:connectivity_failure")
        {
            commands.push("netsh winsock reset");
            commands.push("netsh int ip reset");
            requires_reboot = true;
        }

        let cmd_refs: Vec<&str> = commands.to_vec();
        seq_execute(executor, cmd_refs)?;

        Ok(RepairOutcome {
            status: RepairStatus::Applied,
            message: "Reparo de rede executado".to_string(),
            requires_reboot,
        })
    }
}

pub struct DiskChkdskScanRepair;

impl Repair for DiskChkdskScanRepair {
    fn id(&self) -> &str {
        "disk_chkdsk_scan"
    }

    fn name(&self) -> &str {
        "Verificação de Disco (CHKDSK /scan)"
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Low
    }

    fn requires_admin(&self) -> bool {
        true
    }

    fn requires_restore_point(&self) -> bool {
        false
    }

    fn applies_to(&self, findings: &[Finding]) -> bool {
        has_finding_code(findings, "disk:dirty_bit:")
            && !has_finding_code(findings, "disk:unhealthy:")
    }

    fn dry_run_plan(&self, findings: &[Finding]) -> Vec<String> {
        if self.applies_to(findings) {
            vec!["chkdsk C: /scan".to_string()]
        } else {
            vec![]
        }
    }

    fn execute(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
    ) -> Result<RepairOutcome, RepairError> {
        if has_finding_code(findings, "disk:unhealthy:") {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "ALERTA CRÍTICO: Disco com falha física/SMART detectada. NÃO execute chkdsk. Faça backup imediato!".to_string(),
                requires_reboot: false,
            });
        }

        if !has_finding_code(findings, "disk:dirty_bit:") {
            return Ok(RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Disco saudável, sem dirty bit".to_string(),
                requires_reboot: false,
            });
        }

        executor.execute("chkdsk C: /scan")?;

        Ok(RepairOutcome {
            status: RepairStatus::Applied,
            message: "CHKDSK /scan executado em C:".to_string(),
            requires_reboot: false,
        })
    }
}

pub fn all_repairs() -> Vec<Box<dyn Repair>> {
    vec![
        Box::new(StartStoppedServicesRepair),
        Box::new(ReenumeratePnpDevicesRepair),
        Box::new(SystemIntegrityRepair),
        Box::new(NetworkEscalatedRepair),
        Box::new(DiskChkdskScanRepair),
    ]
}
