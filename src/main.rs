use rustwintool::ui::ui_main;
use rustwintool::{
    backup::{BackupConfig, UsbDrive, detect_usb_drives, run_full_backup},
    elevation,
    engine::DiagnosticEngine,
    logging::log_backup_complete,
    services::RealExecutor,
};
use std::collections::HashMap;

#[derive(Default)]
struct CliArgs {
    diagnose: bool,
    backup: bool,
    backup_drive: Option<String>,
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
    // Programas instalados / portáteis
    no_programs: bool,
    no_winget: bool,
    portable_dirs: Vec<String>,
    // Restauração
    restore: bool,
    restore_drive: Option<String>,
    restore_dest: Option<String>,
    restore_script: bool,
}

fn parse_args(args: &[String]) -> CliArgs {
    let mut cli = CliArgs::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--diagnose" => cli.diagnose = true,
            "--backup" => cli.backup = true,
            "--backup-drive" => {
                if i + 1 < args.len() {
                    cli.backup_drive = Some(args[i + 1].clone());
                    i += 1;
                }
            }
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
            "--no-programs" => cli.no_programs = true,
            "--no-winget" => cli.no_winget = true,
            "--portable-dir" => {
                if i + 1 < args.len() {
                    cli.portable_dirs.push(args[i + 1].clone());
                    i += 1;
                }
            }
            "--restore" => cli.restore = true,
            "--restore-drive" => {
                if i + 1 < args.len() {
                    cli.restore_drive = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--restore-dest" => {
                if i + 1 < args.len() {
                    cli.restore_dest = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--restore-script" => cli.restore_script = true,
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
    println!("  --backup             Executa backup de perfil e programas para HD externo");
    println!();
    println!("Opcoes de diagnostico:");
    println!("  --dry-run            Simula reparos/backup sem executar");
    println!("  --json               Saida em JSON");
    println!("  --export <arquivo>   Exporta resultados para JSON");
    println!(
        "  --category <cat>     Filtra por categoria (eventlog, disk, services, drivers, integrity, network)"
    );
    println!("  --severity <sev>     Filtra por severidade (info, warning, critical)");
    println!("  --no-confirm         Pula confirmacao antes de cada reparo");
    println!("  -v, --verbose        Saida detalhada");
    println!();
    println!("Opcoes de backup:");
    println!("  --backup-drive <letra>  Especifica drive USB (ex: E:) para backup nao-interativo");
    println!("  --no-programs           Nao inventaria programas instalados (Registro)");
    println!("  --no-winget             Nao executa a exportacao do winget");
    println!("  --portable-dir <pasta>  Pasta de aplicativos portateis (repetivel)");
    println!();
    println!("Opcoes de restauracao:");
    println!("  --restore               Restaura programas/perfil do snapshot mais recente");
    println!("  --restore-drive <letra> Drive do snapshot (sem essa opcao, varre todos)");
    println!("  --restore-dest <dir>    Destino da restauracao (default: perfil do usuario)");
    println!("  --restore-script        Executa o reinstall-programas.ps1 do snapshot");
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
    println!("  cargo run -- --backup --dry-run");
    println!("  cargo run -- --backup --backup-drive E: --dry-run");
    println!("  cargo run -- --backup --backup-drive E: --portable-dir C:\\Tools");
    println!("  cargo run -- --restore --restore-drive E: --restore-dest C:\\");
    println!("  cargo run -- --restore --restore-drive E: --restore-script");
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
        println!(
            "  {} - {} (Risco: {:?}, Admin: {})",
            repair.id(),
            repair.name(),
            repair.risk(),
            if repair.requires_admin() {
                "Sim"
            } else {
                "Nao"
            }
        );
    }
}

fn filter_findings(
    findings: Vec<rustwintool::diagnostics::Finding>,
    cli: &CliArgs,
) -> Vec<rustwintool::diagnostics::Finding> {
    findings
        .into_iter()
        .filter(|f| {
            let mut ok = true;
            if let Some(cat) = &cli.category {
                let cat_lower = cat.to_lowercase();
                let match_cat = match cat_lower.as_str() {
                    "eventlog" => matches!(
                        f.category,
                        rustwintool::diagnostics::SymptomCategory::EventLog
                    ),
                    "disk" => matches!(f.category, rustwintool::diagnostics::SymptomCategory::Disk),
                    "services" => matches!(
                        f.category,
                        rustwintool::diagnostics::SymptomCategory::Services
                    ),
                    "drivers" => matches!(
                        f.category,
                        rustwintool::diagnostics::SymptomCategory::Drivers
                    ),
                    "integrity" => matches!(
                        f.category,
                        rustwintool::diagnostics::SymptomCategory::Integrity
                    ),
                    "network" => matches!(
                        f.category,
                        rustwintool::diagnostics::SymptomCategory::Network
                    ),
                    _ => true,
                };
                ok = ok && match_cat;
            }
            if let Some(sev) = &cli.severity {
                let match_sev = match sev.to_lowercase().as_str() {
                    "info" => matches!(f.severity, rustwintool::diagnostics::Severity::Info),
                    "warning" => matches!(f.severity, rustwintool::diagnostics::Severity::Warning),
                    "critical" => {
                        matches!(f.severity, rustwintool::diagnostics::Severity::Critical)
                    }
                    _ => true,
                };
                ok = ok && match_sev;
            }
            ok
        })
        .collect()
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
    println!(
        "Modo: {}",
        if cli.dry_run {
            "DRY-RUN (simulacao)"
        } else {
            "EXECUCAO REAL"
        }
    );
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
        println!(
            "Diagnostico concluido em {:.2}s",
            diag_duration.as_secs_f64()
        );
        return;
    }

    print_summary(&findings);
    println!(
        "Diagnostico concluido em {:.2}s",
        diag_duration.as_secs_f64()
    );

    println!("\n=== Resultados do Diagnostico ===");
    for finding in &findings {
        let severity_str = match finding.severity {
            rustwintool::diagnostics::Severity::Info => "INFO",
            rustwintool::diagnostics::Severity::Warning => "AVISO",
            rustwintool::diagnostics::Severity::Critical => "CRITICO",
        };
        println!("[{}] {} - {}", severity_str, finding.code, finding.message);
        if cli.verbose {
            println!(
                "    Fonte: {} | Timestamp: {}",
                finding.source,
                finding.timestamp.format("%Y-%m-%d %H:%M:%S UTC")
            );
        }
    }

    // Check for disk:unhealthy and recommend backup
    let has_disk_unhealthy = findings
        .iter()
        .any(|f| f.code.starts_with("disk:unhealthy:"));
    if has_disk_unhealthy {
        println!("\n!!! ALERTA CRÍTICO: Falha física de disco/SMART detectada !!!");
        println!("RECOMENDAÇÃO: Execute backup para HD externo ANTES de tentar qualquer reparo.");
        println!("Use: cargo run -- --backup (ou digite B no menu interativo)");
    }

    let applicable_repairs = engine.filter_applicable_repairs(&findings);

    if applicable_repairs.is_empty() {
        println!("\nNenhum reparo aplicavel para os problemas detectados.");
        return;
    }

    println!(
        "\n=== Reparos Aplicaveis ({}) ===",
        applicable_repairs.len()
    );
    for (i, repair) in applicable_repairs.iter().enumerate() {
        println!(
            "{}. {} (Risco: {:?}, Admin: {})",
            i + 1,
            repair.name(),
            repair.risk(),
            if repair.requires_admin() {
                "Sim"
            } else {
                "Nao"
            }
        );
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
            println!(
                "\n=== Resultados dos Reparos ({:.2}s) ===",
                repair_duration.as_secs_f64()
            );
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

fn run_backup_cli(cli: &CliArgs) {
    println!("=== RustWinTool - Backup de Perfil e Programas ===");
    println!(
        "Modo: {}",
        if cli.dry_run {
            "DRY-RUN (simulacao)"
        } else {
            "EXECUCAO REAL"
        }
    );
    println!();

    let runner = RealExecutor;
    let drives = match detect_usb_drives(&runner) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Erro ao detectar drives USB: {}", e);
            std::process::exit(1);
        }
    };

    if drives.is_empty() {
        eprintln!("Nenhum drive USB detectado. Conecte um HD externo e tente novamente.");
        std::process::exit(1);
    }

    let selected_drive = if let Some(drive_letter) = &cli.backup_drive {
        let letter = drive_letter.trim_end_matches(':').to_uppercase();
        drives
            .iter()
            .find(|d| d.letter.eq_ignore_ascii_case(&letter))
    } else {
        // Interactive selection
        println!("Drives USB detectados:");
        for (i, drive) in drives.iter().enumerate() {
            println!(
                "  {} - {} ({}:) - {:.1} GB livres",
                i + 1,
                drive.label,
                drive.letter,
                drive.free_gb
            );
        }
        println!("\nEscolha o drive (1-{}): ", drives.len());
        let mut input = String::new();
        std::io::stdin()
            .read_line(&mut input)
            .expect("Erro ao ler entrada");
        let input = input.trim();
        let choice: usize = match input.parse() {
            Ok(n) if n >= 1 && n <= drives.len() => n,
            _ => {
                eprintln!("Opção inválida.");
                std::process::exit(1);
            }
        };
        Some(&drives[choice - 1])
    };

    let drive = match selected_drive {
        Some(d) => d,
        None => {
            eprintln!(
                "Drive não encontrado: {}",
                cli.backup_drive.as_ref().unwrap()
            );
            std::process::exit(1);
        }
    };

    let config = BackupConfig {
        dry_run: cli.dry_run,
        folders: BackupConfig::default().folders,
        inventory_programs: !cli.no_programs,
        winget_export: !cli.no_winget,
        portable_folders: cli.portable_dirs.iter().fold(
            rustwintool::backup::DEFAULT_PORTABLE_FOLDERS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            |mut acc: Vec<String>, dir| {
                if !acc.iter().any(|f| f.eq_ignore_ascii_case(dir)) {
                    acc.push(dir.clone());
                }
                acc
            },
        ),
    };

    if cli.dry_run {
        print_backup_preview(&config, drive, &runner);
    }

    println!("\nDrive selecionado: {} ({})", drive.label, drive.letter);
    println!("Espaço livre: {:.1} GB", drive.free_gb);
    println!(
        "\nIniciando backup{}...",
        if cli.dry_run { " (DRY-RUN)" } else { "" }
    );

    let start = std::time::Instant::now();
    match run_full_backup(&runner, drive, &config) {
        Ok(stats) => {
            let duration = start.elapsed();
            println!(
                "\n=== Backup concluído em {:.1}s ===",
                duration.as_secs_f64()
            );
            println!("Arquivos copiados: {}", stats.copied_files);
            println!(
                "Arquivos ignorados (inalterados): {}",
                stats.skipped_unchanged
            );
            println!("Arquivos com falha: {}", stats.failed_files);
            println!(
                "Bytes copiados: {} ({:.2} MB)",
                stats.copied_bytes,
                stats.copied_bytes as f64 / (1024.0 * 1024.0)
            );

            // Log to audit
            let _ = log_backup_complete(&drive.letter, &stats, cli.dry_run);
        }
        Err(e) => {
            eprintln!("\nErro durante o backup: {}", e);
            let stats = rustwintool::backup::BackupStats::default();
            let _ = log_backup_complete(&drive.letter, &stats, cli.dry_run);
            std::process::exit(1);
        }
    }
}

/// Mostra, antes de simular, o que o backup detectou (contagem de programas e
/// tamanho estimado das pastas portáteis).
fn print_backup_preview(
    config: &BackupConfig,
    drive: &UsbDrive,
    runner: &dyn rustwintool::services::CommandRunner,
) {
    println!("=== Simulação (DRY-RUN) ===");

    if config.inventory_programs {
        let programs = rustwintool::programs::collect_installed_programs();
        let (system, user) = rustwintool::programs::count_by_scope(&programs);
        println!(
            "Programas detectados: {} ({} do usuário, {} do sistema)",
            programs.len(),
            user,
            system
        );
        if config.winget_export {
            println!(
                "winget: {}",
                if rustwintool::backup::winget_available(runner) {
                    "disponível (manifesto será exportado)"
                } else {
                    "NÃO encontrado — prosseguindo sem manifesto"
                }
            );
        }
    } else {
        println!("Inventário de programas: desativado (--no-programs)");
    }

    let folders = config.resolved_portable_folders();
    if folders.is_empty() {
        println!("Pastas portáteis: nenhuma");
    } else {
        let estimated = rustwintool::programs::estimate_portable_size(&folders) as f64
            / (1024.0 * 1024.0 * 1024.0);
        println!(
            "Pastas portáteis: {} (estimado {:.2} GB)",
            folders.len(),
            estimated
        );
        for folder in &folders {
            let exists = std::path::Path::new(folder).is_dir();
            println!(
                "  - {}{}",
                folder,
                if exists { "" } else { " (não encontrada)" }
            );
        }
    }

    println!(
        "Espaço livre no drive {}: {:.1} GB",
        drive.letter, drive.free_gb
    );
    println!();
}

/// Snapshots disponíveis: só do drive informado ou varrendo todas as letras.
fn find_snapshots(cli: &CliArgs) -> Vec<(String, rustwintool::restore::SnapshotInfo)> {
    let letters: Vec<String> = match &cli.restore_drive {
        Some(letter) => vec![letter.clone()],
        None => ('A'..='Z')
            .map(|c| c.to_string())
            .filter(|l| std::path::Path::new(&format!("{}:\\", l)).exists())
            .collect(),
    };

    let mut snapshots = Vec::new();
    for letter in letters {
        if let Ok(found) = rustwintool::restore::list_snapshots(&letter) {
            snapshots.extend(found.into_iter().map(|snapshot| (letter.clone(), snapshot)));
        }
    }
    snapshots.sort_by(|a, b| b.1.timestamp.cmp(&a.1.timestamp));
    snapshots
}

fn print_snapshot(snapshot: &rustwintool::restore::SnapshotInfo) {
    println!("Snapshot: {}", snapshot.path.display());
    if let Some(created) = snapshot.created {
        println!("  Criado: {}", created.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    println!(
        "  Tamanho: {:.2} MB",
        snapshot.size_bytes as f64 / (1024.0 * 1024.0)
    );
    println!(
        "  Pastas de perfil: {:?}",
        if snapshot.profile_folders.is_empty() {
            vec!["nenhuma".to_string()]
        } else {
            snapshot.profile_folders.clone()
        }
    );
    println!(
        "  Aplicativos portáteis: {:?}",
        if snapshot.portable_apps.is_empty() {
            vec!["nenhum".to_string()]
        } else {
            snapshot.portable_apps.clone()
        }
    );

    println!(
        "  Programas catalogados: {}{}",
        snapshot.programs.len(),
        if snapshot.has_reinstall_script {
            " (reinstall-programas.ps1 disponível)"
        } else {
            ""
        }
    );
    for program in &snapshot.programs {
        println!(
            "    - {} [{}]{}",
            program.name,
            program.scope.as_str(),
            program
                .version
                .as_ref()
                .map(|v| format!(" v{}", v))
                .unwrap_or_default()
        );
    }

    for artifact in &snapshot.legacy_artifacts {
        println!(
            "  Snapshot legado sem programas-instalados.json: consulte manualmente {}",
            artifact
        );
    }
}

fn run_restore_cli(cli: &CliArgs) {
    println!("=== RustWinTool - Restauração de Programas ===");
    println!(
        "Modo: {}",
        if cli.dry_run {
            "DRY-RUN (simulação)"
        } else {
            "EXECUÇÃO REAL"
        }
    );

    let snapshots = find_snapshots(cli);
    if snapshots.is_empty() {
        eprintln!(
            "Nenhum snapshot encontrado{}. Conecte o HD de backup ou use --restore-drive.",
            cli.restore_drive
                .as_ref()
                .map(|d| format!(" em {}:", d))
                .unwrap_or_default()
        );
        std::process::exit(1);
    }

    let (drive, snapshot) = &snapshots[0];
    println!("\nSnapshot mais recente (drive {}):", drive);
    print_snapshot(snapshot);

    let dest = cli.restore_dest.as_deref().unwrap_or("%USERPROFILE%");
    let dest = rustwintool::backup::expand_env(dest);
    let dest_path = std::path::PathBuf::from(&dest);

    if cli.dry_run {
        println!("\nPlano de restauração:");
        println!(
            "  - Perfil ({} pastas) → {}",
            snapshot.profile_folders.len(),
            dest
        );
        println!(
            "  - Portáteis ({} apps) → {}",
            snapshot.portable_apps.len(),
            dest
        );
        println!("Nada foi copiado (DRY-RUN).");
        return;
    }

    println!("\nRestaurar perfil e portáteis em {}? (s/N): ", dest);
    let mut confirm = String::new();
    std::io::stdin()
        .read_line(&mut confirm)
        .expect("Erro ao ler entrada");
    if !confirm.trim().eq_ignore_ascii_case("s") {
        println!("Restauração cancelada.");
        return;
    }

    let profile = rustwintool::restore::restore_profile(&snapshot.path, &dest_path, false);
    let portable = rustwintool::restore::restore_portable(&snapshot.path, &dest_path, &[], false);

    let mut total = rustwintool::backup::BackupStats::default();
    for result in [profile, portable] {
        match result {
            Ok(stats) => {
                println!(
                    "  Copiados: {} | Ignorados: {} | Falhas: {} | {:.2} MB",
                    stats.copied_files,
                    stats.skipped_unchanged,
                    stats.failed_files,
                    stats.copied_bytes as f64 / (1024.0 * 1024.0)
                );
                total.copied_files += stats.copied_files;
                total.skipped_unchanged += stats.skipped_unchanged;
                total.failed_files += stats.failed_files;
                total.copied_bytes += stats.copied_bytes;
            }
            Err(e) => eprintln!("  Erro na restauração: {}", e),
        }
    }

    rustwintool::restore::log_restore_summary(&snapshot.path, &total, false);

    // Script de reinstalação: executa quando pedido, senão mostra as instruções.
    match rustwintool::restore::reinstall_script_path(&snapshot.path) {
        Some(script) if cli.restore_script => {
            println!("\nExecutando {}...", script.display());
            if let Err(e) = rustwintool::restore::run_reinstall_script(&snapshot.path) {
                eprintln!("Erro ao executar o script de reinstalação: {}", e);
            }
        }
        Some(script) => println!(
            "\nPara reinstalar os programas catalogados, revise e execute:\n  {}",
            script.display()
        ),
        None => println!("\nSnapshot sem reinstall-programas.ps1 (backup legado)."),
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
    } else if cli.backup {
        elevation::require_elevation_or_exit(&args);
        run_backup_cli(&cli);
    } else if cli.restore {
        run_restore_cli(&cli);
    } else {
        ui_main();
    }
}
