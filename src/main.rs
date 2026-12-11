use rustwintool::ui::ui_main;
use rustwintool::{engine::DiagnosticEngine, elevation, services::RealExecutor};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    
    if args.iter().any(|a| a == "--diagnose") {
        let dry_run = args.iter().any(|a| a == "--dry-run");
        run_diagnostic_assistant(dry_run, &args);
    } else {
        ui_main();
    }
}

fn run_diagnostic_assistant(dry_run: bool, args: &[String]) {
    elevation::require_elevation_or_exit(args);
    
    println!("=== RustWinTool - Assistente de Diagnóstico e Reparo ===");
    println!("Modo: {}", if dry_run { "DRY-RUN (simulação)" } else { "EXECUÇÃO REAL" });
    println!();
    
    let runner = RealExecutor;
    let engine = DiagnosticEngine::new();
    
    println!("Executando diagnósticos...");
    let findings = match engine.run_diagnostics(&runner) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Erro nos diagnósticos: {}", e);
            std::process::exit(1);
        }
    };
    
    println!("\n=== Resultados do Diagnóstico ===");
    if findings.is_empty() {
        println!("Nenhum problema detectado. Sistema saudável!");
        return;
    }
    
    for finding in &findings {
        let severity_str = match finding.severity {
            rustwintool::diagnostics::Severity::Info => "INFO",
            rustwintool::diagnostics::Severity::Warning => "AVISO",
            rustwintool::diagnostics::Severity::Critical => "CRÍTICO",
        };
        println!("[{}] {} - {}", severity_str, finding.code, finding.message);
    }
    
    let applicable_repairs = engine.filter_applicable_repairs(&findings);
    
    if applicable_repairs.is_empty() {
        println!("\nNenhum reparo aplicável para os problemas detectados.");
        return;
    }
    
    println!("\n=== Reparos Aplicáveis ===");
    for repair in &applicable_repairs {
        println!("- {} (Risco: {:?})", repair.name(), repair.risk());
        for step in repair.dry_run_plan(&findings) {
            println!("    * {}", step);
        }
    }
    
    if dry_run {
        println!("\n=== Modo DRY-RUN: Nenhum reparo executado ===");
        return;
    }
    
    println!("\n=== Executando Reparos ===");
    match engine.execute_repairs(&runner, &findings, false, true) {
        Ok(outcomes) => {
            println!("\n=== Resultados dos Reparos ===");
            for outcome in &outcomes {
                let status_str = match outcome.status {
                    rustwintool::repairs::RepairStatus::Applied => "APLICADO",
                    rustwintool::repairs::RepairStatus::AlreadyHealthy => "JÁ SAUDÁVEL",
                    rustwintool::repairs::RepairStatus::SkippedDryRun => "PULADO (DRY-RUN)",
                    rustwintool::repairs::RepairStatus::RequiresReboot => "REQUER REINICIALIZAÇÃO",
                };
                println!("[{}] {}", status_str, outcome.message);
                if outcome.requires_reboot {
                    println!("    >> REINICIALIZAÇÃO NECESSÁRIA <<");
                }
            }
            
            if outcomes.iter().any(|o| o.requires_reboot) {
                println!("\n⚠ Alguns reparos requerem reinicialização do sistema.");
            }
        }
        Err(e) => {
            eprintln!("Erro ao executar reparos: {}", e);
            std::process::exit(1);
        }
    }
}