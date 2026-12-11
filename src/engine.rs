use crate::diagnostics::{Check, DiagnosticResult, Finding};
use crate::logging::{log_diagnostic_complete, log_diagnostic_start, log_repair_executed, log_repair_plan, log_restore_point_created};
use crate::repairs::{Repair, RepairError, RepairOutcome, RepairStatus};
use crate::services::{CommandExecutor, CommandRunner};

pub struct DiagnosticEngine {
    pub checks: Vec<Box<dyn Check>>,
    pub repairs: Vec<Box<dyn Repair>>,
}

impl DiagnosticEngine {
    pub fn new() -> Self {
        Self {
            checks: crate::diagnostics::all_checks(),
            repairs: crate::repairs::all_repairs(),
        }
    }

    pub fn run_diagnostics(&self, runner: &dyn CommandRunner) -> DiagnosticResult {
        let mut all_findings = Vec::new();

        for check in &self.checks {
            log_diagnostic_start(check.id(), false)?;
            let findings = check.run(runner)?;
            log_diagnostic_complete(check.id(), &findings, false)?;
            all_findings.extend(findings);
        }

        Ok(all_findings)
    }

    pub fn filter_applicable_repairs(&self, findings: &[Finding]) -> Vec<&dyn Repair> {
        self.repairs
            .iter()
            .filter(|r| r.applies_to(findings))
            .map(|r| r.as_ref())
            .collect()
    }

    pub fn execute_repairs(
        &self,
        executor: &dyn CommandExecutor,
        findings: &[Finding],
        dry_run: bool,
        confirm: bool,
    ) -> Result<Vec<RepairOutcome>, RepairError> {
        let applicable_repairs = self.filter_applicable_repairs(findings);
        
        if applicable_repairs.is_empty() {
            return Ok(vec![RepairOutcome {
                status: RepairStatus::AlreadyHealthy,
                message: "Nenhum reparo aplicável encontrado".to_string(),
                requires_reboot: false,
            }]);
        }

        let mut outcomes = Vec::new();
        let mut restore_point_created = false;

        for repair in applicable_repairs {
            let plan = repair.dry_run_plan(findings);
            
            if dry_run {
                log_repair_plan(repair.id(), findings, &plan, true)?;
                outcomes.push(RepairOutcome {
                    status: RepairStatus::SkippedDryRun,
                    message: format!("DRY-RUN: {} - {}", repair.name(), plan.join("; ")),
                    requires_reboot: false,
                });
                continue;
            }

            log_repair_plan(repair.id(), findings, &plan, false)?;

            if confirm {
                println!("\n=== Reparo: {} ===", repair.name());
                println!("Risco: {:?}", repair.risk());
                println!("Plano:");
                for step in &plan {
                    println!("  - {}", step);
                }
                print!("Executar este reparo? (s/N): ");
                use std::io::{self, Write};
                io::stdout().flush()?;
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                if !input.trim().eq_ignore_ascii_case("s") {
                    outcomes.push(RepairOutcome {
                        status: RepairStatus::SkippedDryRun,
                        message: format!("Reparo '{}' pulado pelo usuário", repair.name()),
                        requires_reboot: false,
                    });
                    continue;
                }
            }

            if repair.requires_restore_point() && !restore_point_created {
                println!("Criando ponto de restauração do sistema...");
                match create_restore_point(executor) {
                    Ok(_) => {
                        log_restore_point_created(true)?;
                        println!("Ponto de restauração criado com sucesso.");
                        restore_point_created = true;
                    }
                    Err(e) => {
                        log_restore_point_created(false)?;
                        println!("Aviso: Falha ao criar ponto de restauração: {}", e);
                    }
                }
            }

            let outcome = repair.execute(executor, findings)?;
            let requires_reboot = outcome.requires_reboot;
            log_repair_executed(repair.id(), findings, &outcome, false)?;
            outcomes.push(outcome);

            if requires_reboot {
                println!("Aviso: Este reparo requer reinicialização para ter efeito completo.");
            }
        }

        Ok(outcomes)
    }
}

fn create_restore_point(executor: &dyn CommandExecutor) -> Result<(), std::io::Error> {
    executor.execute(r#"Checkpoint-Computer -Description "RustWinTool Pre-Repair" -RestorePointType "MODIFY_SETTINGS""#)
}

impl Default for DiagnosticEngine {
    fn default() -> Self {
        Self::new()
    }
}