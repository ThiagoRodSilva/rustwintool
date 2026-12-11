use rustwintool::ui::ui_main;
use rustwintool::{engine::DiagnosticEngine, elevation, services::RealExecutor};
use std::collections::HashMap;

#[derive(Default)]
struct CliArgs {
    diagnose: bool,
    dry_run: bool,
    json: bool,
    export: Option<String>,
    category: Option<String>,
    severity: Option<String>,
    no_confirm: bool,
    list_categories: bool,
    list_checks: bool,
    list_repairs: bool,
    verbose: bool,
    help: bool,
}

fn parse_args(args: &[String]) -> CliArgs {
    let mut cli = CliArgs::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--diagnose" => cli.diagnose = true,
            "--dry-run" => cli.dry_run = true,
            "--json" => cli.json = true,
            "--export" => {
                if i + 1 < args.len() {
                    cli.export = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--category" => {
                if i + 1 < args.len() {
                    cli.category = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--severity" => {
                if i + 1 < args.len() {
                    cli.severity = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--no-confirm" => cli.no_confirm = true,
            "--list-categories" => cli.list_categories = true,
            "--list-checks" => cli.list_checks = true,
            "--list-repairs" => cli.list_repairs = true,
            "-v" | "--verbose" => cli.verbose = true,
            "-h" | "--help" => cli.help = true,
            _ => {}
        }
        i += 1;
    }
    cli
}

fn print_help() {
    println!("RustWinTool - Assistente de Diagnostico e Reparo do Windows");
    println!();
    println!("Uso:");
    println!("  cargo run -- [OPCOES]");
    println!();
    println!("Modos:");
    println!("  (sem argumentos)     Menu interativo tradicional");
    println!("  --diagnose           Executa diagnosticos completos");
    println!();
    println!("Opcoes de diagnostico:");
    println!("  --dry-run            Simula reparos sem executar");
    println!("  --json               Saida em JSON");
    println!("  --export <arquivo>   Exporta resultados para JSON");
    println!("  --category <cat>     Filtra por categoria (eventlog, disk, services, drivers, integrity, network)");
    println!("  --severity <sev>     Filtra por severidade (info, warning, critical)");
    println!("  --no-confirm         Pula confirmacao antes de cada reparo");
    println!("  -v, --verbose        Saida detalhada");
    println!();
    println!("Opcoes de listagem:");
    println!("  --list-categories    Lista categorias disponiveis");
    println!("  --list-checks        Lista verificacoes disponiveis");
    println!("  --list-repairs       Lista reparos disponiveis");
    println!("  -h, --help           Mostra esta ajuda");
    println!();
    println!("Exemplos:");
    println!("  cargo run -- --diagnose --dry-run");
    println!("  cargo run -- --diagnose --export report.json --json");
    println!("  cargo run -- --diagnose --category disk --severity critical");
}

fn list_categories() {
    println!("Categorias disponiveis:");
    println!("  eventlog   - Log de Eventos do Windows");
    println!("  disk       - Saude do Disco (SMART, dirty bit, confiabilidade)");
    println!("  services   - Servicos do Windows (automaticos parados)");
    println!("  drivers    - Drivers com erro (PnP)");
    println!("  integrity  - Integridade do Sistema (DISM, SFC)");
    println!("  network    - Saude da Rede (adaptadores, DNS, conectividade)");
}

fn list_checks() {
    let engine = DiagnosticEngine::new();
    println!("Verificacoes disponiveis:");
    for check in &engine.checks {
        println!("  {} - {}", check.id(), check.name());
    }
}

fn list_repairs() {
    let engine = DiagnosticEngine::new();
    println!("Reparos disponiveis:");
    for repair in &engine.repairs {
        println!("  {} - {} (Risco: {:?}, Admin: {})", 
            repair.id(), repair.name(), repair.risk(), 
            if repair.requires_admin() { "Sim" } else { "Nao" });
    }
}

fn filter_findings(findings: Vec<rustwintool::diagnostics::Finding>, cli: &CliArgs) -> Vec<rustwintool::diagnostics::Finding> {
    findings.into_iter().filter(|f| {
        let mut ok = true;
        if let Some(cat) = &cli.category {
            let cat_lower = cat.to_lowercase();
            let match_cat = match cat_lower.as_str() {
                "eventlog" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::EventLog),
                "disk" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Disk),
                "services" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Services),
                "drivers" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Drivers),
                "integrity" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Integrity),
                "network" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Network),
                _ => true,
            };
            ok = ok && match_cat;
        }
        if let Some(sev) = &cli.severity {
            let match_sev = match sev.to_lowercase().as_str() {
                "info" => matches!(f.severity, rustwintool::diagnostics::Severity::Info),
                "warning" => matches!(f.severity, rustwintool::diagnostics::Severity::Warning),
                "critical" => matches!(f.severity, rustwintool::diagnostics::Severity::Critical),
                _ => true,
            };
            ok = ok && match_sev;
        }
        ok
    }).collect()
}

fn print_summary(findings: &[rustwintool::diagnostics::Finding]) {
    let mut by_severity: HashMap<rustwintool::diagnostics::Severity, usize> = HashMap::new();
    let mut by_category: HashMap<rustwintool::diagnostics::SymptomCategory, usize> = HashMap::new();
    
    for f in findings {
        *by_severity.entry(f.severity).or_insert(0) += 1;
        *by_category.entry(f.category).or_insert(0) += 1;
    }
    
    println!("\n=== Resumo ===");
    println!("Total de achados: {}", findings.len());
    for (sev, count) in &by_severity {
        println!("  {:?}: {}", sev, count);
    }
    for (cat, count) in &by_category {
        println!("  {:?}: {}", cat, count);
    }
}

fn run_diagnostic_assistant(cli: &CliArgs, _args: &[String]) {
    println!("=== RustWinTool - Assistente de Diagnostico e Reparo ===");
    println!("Modo: {}", if cli.dry_run { "DRY-RUN (simulacao)" } else { "EXECUCAO REAL" });
    println!();
    
    let runner = RealExecutor;
    let engine = DiagnosticEngine::new();
    
    if cli.verbose {
        println!("Iniciando verificacoes ({} checks)...", engine.checks.len());
    }
    
    let start = std::time::Instant::now();
    let findings = match engine.run_diagnostics(&runner) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Erro nos diagnosticos: {}", e);
            std::process::exit(1);
        }
    };
    let diag_duration = start.elapsed();
    
    let findings = filter_findings(findings, cli);
    
    if cli.json || cli.export.is_some() {
        let json = serde_json::to_string_pretty(&findings).unwrap_or_default();
        if cli.json {
            println!("{}", json);
        }
        if let Some(path) = &cli.export {
            std::fs::write(path, &json).ok();
            if cli.verbose {
                println!("Resultados exportados para: {}", path);
            }
        }
        if cli.export.is_some() && !cli.json {
            return;
        }
    }
    
    if findings.is_empty() {
        println!("Nenhum problema detectado. Sistema saudavel!");
        println!("Diagnostico concluido em {:.2}s", diag_duration.as_secs_f64());
        return;
    }
    
    print_summary(&findings);
    println!("Diagnostico concluido em {:.2}s", diag_duration.as_secs_f64());
    
    println!("\n=== Resultados do Diagnostico ===");
    for finding in &findings {
        let severity_str = match finding.severity {
            rustwintool::diagnostics::Severity::Info => "INFO",
            rustwintool::diagnostics::Severity::Warning => "AVISO",
            rustwintool::diagnostics::Severity::Critical => "CRITICO",
        };
        println!("[{}] {} - {}", severity_str, finding.code, finding.message);
        if cli.verbose {
            println!("    Fonte: {} | Timestamp: {}", finding.source, finding.timestamp.format("%Y-%m-%d %H:%M:%S UTC"));
        }
    }
    
    let applicable_repairs = engine.filter_applicable_repairs(&findings);
    
    if applicable_repairs.is_empty() {
        println!("\nNenhum reparo aplicavel para os problemas detectados.");
        return;
    }
    
    println!("\n=== Reparos Aplicaveis ({}) ===", applicable_repairs.len());
    for (i, repair) in applicable_repairs.iter().enumerate() {
        println!("{}. {} (Risco: {:?}, Admin: {})", 
            i + 1, repair.name(), repair.risk(),
            if repair.requires_admin() { "Sim" } else { "Nao" });
        for step in repair.dry_run_plan(&findings) {
            println!("    -> {}", step);
        }
    }
    
    if cli.dry_run {
        println!("\n=== Modo DRY-RUN: Nenhum reparo executado ===");
        return;
    }
    
    println!("\n=== Executando Reparos ===");
    let confirm = !cli.no_confirm;
    let repair_start = std::time::Instant::now();
    match engine.execute_repairs(&runner, &findings, false, confirm) {
        Ok(outcomes) => {
            let repair_duration = repair_start.elapsed();
            println!("\n=== Resultados dos Reparos ({:.2}s) ===", repair_duration.as_secs_f64());
            let mut applied = 0;
            let mut skipped = 0;
            let mut reboot_needed = false;
            
            for outcome in &outcomes {
                let status_str = match outcome.status {
                    rustwintool::repairs::RepairStatus::Applied => {
                        applied += 1;
                        "APLICADO"
                    }
                    rustwintool::repairs::RepairStatus::AlreadyHealthy => "JA SAUDAVEL",
                    rustwintool::repairs::RepairStatus::SkippedDryRun => {
                        skipped += 1;
                        "PULADO"
                    }
                    rustwintool::repairs::RepairStatus::RequiresReboot => {
                        reboot_needed = true;
                        "REQUER REINICIALIZACAO"
                    }
                };
                println!("[{}] {}", status_str, outcome.message);
                if outcome.requires_reboot {
                    println!("    >> REINICIALIZACAO NECESSARIA <<");
                }
            }
            
            println!("\n=== Resumo dos Reparos ===");
            println!("  Aplicados: {}", applied);
            println!("  Pulados: {}", skipped);
            if reboot_needed {
                println!("\nAviso: Alguns reparos requerem reinicializacao do sistema.");
            }
        }
        Err(e) => {
            eprintln!("Erro ao executar reparos: {}", e);
            std::process::exit(1);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cli = parse_args(&args);

    if cli.help {
        print_help();
        return;
    }

    if cli.list_categories {
        list_categories();
        return;
    }

    if cli.list_checks {
        list_checks();
        return;
    }

    if cli.list_repairs {
        list_repairs();
        return;
    }

    if cli.diagnose {
        elevation::require_elevation_or_exit(&args);
        run_diagnostic_assistant(&cli, &args);
    } else {
        ui_main();
    }
}
