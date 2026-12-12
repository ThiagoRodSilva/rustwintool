use crate::backup::{BackupConfig, detect_usb_drives, run_full_backup};
use crate::logging::log_backup_complete;
use crate::services::{
    CommandExecutor, RealExecutor, comands, execute, seq_execute, shutdown_if_enabled,
};
use crate::shell::SHELL;
use std::io;
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    ToggleShutdown,
    RunRepair,
    RunDiagnostic,
    RunBackup,
    RunProgramsRestore,
    RunCommand(u8),
    Invalid,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    EmptyInput,
}

pub fn parse_menu_input(input: &str, max_option: u8) -> Result<MenuAction, ParseError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(ParseError::EmptyInput);
    }

    match input.to_uppercase().as_str() {
        "S" => Ok(MenuAction::Quit),
        "0" => Ok(MenuAction::ToggleShutdown),
        "R" => Ok(MenuAction::RunRepair),
        "A" => Ok(MenuAction::RunDiagnostic),
        "B" => Ok(MenuAction::RunBackup),
        "P" => Ok(MenuAction::RunProgramsRestore),
        _ => match input.parse::<u8>() {
            Ok(n) if n >= 1 && n <= max_option => Ok(MenuAction::RunCommand(n)),
            _ => Ok(MenuAction::Invalid),
        },
    }
}

pub fn ui_main() {
    let executor = RealExecutor;
    ui_main_with_executor(&executor)
}

pub fn ui_main_with_executor<E: CommandExecutor>(executor: &E) {
    let mut shutdown_enabled = false;

    loop {
        let _ = execute(executor, "cls");
        println!("RustWinTool");
        println!("----------------");

        println!(
            "0 - Desligar PC após comando: {}",
            if shutdown_enabled {
                "LIGADO"
            } else {
                "DESLIGADO"
            }
        );
        println!("----------------");

        let mut n: u8 = 1;
        for i in SHELL {
            println!("{} - {}", n, i.0);
            n += 1;
        }

        println!("Digite (S) para sair.");
        println!(
            "Execute esse comando em outro terminal para configurações mais avançadas: irm christitus.com/win | iex"
        );
        println!("----------------");
        println!("Para usar os comandos de reparo do Windows, digite (R) e pressione Enter.");
        println!("Para usar o Assistente de Diagnóstico e Reparo, digite (A) e pressione Enter.");
        println!(
            "Para fazer Backup de Perfil e Programas (HD Externo), digite (B) e pressione Enter."
        );
        println!("Para restaurar Programas de um backup existente, digite (P) e pressione Enter.");
        println!("----------------");
        println!("Escolha um comando: ");
        let mut r_user = String::new();

        io::stdin().read_line(&mut r_user).expect("Numero inválido");

        let input = r_user.trim();

        match parse_menu_input(input, n) {
            Ok(MenuAction::Quit) => {
                println!("Saindo...");
                break;
            }
            Ok(MenuAction::ToggleShutdown) => {
                shutdown_enabled = !shutdown_enabled;
                println!(
                    "Shutdown após comando: {}",
                    if shutdown_enabled {
                        "ATIVADO"
                    } else {
                        "DESATIVADO"
                    }
                );
                let _ = execute(executor, "Start-Sleep -Seconds 1");
                continue;
            }
            Ok(MenuAction::RunRepair) => {
                println!("Executando comandos sequenciais...");
                let _ = seq_execute(
                    executor,
                    vec![
                        "sfc /scannow",
                        "dism /online /cleanup-image /restorehealth",
                        "Repair-WindowsImage -Online -RestoreHealth",
                    ],
                );
                let _ = shutdown_if_enabled(executor, shutdown_enabled);
                println!("\nPressione Enter para continuar...");
                let _ = std::io::stdin().read_line(&mut String::new());
                continue;
            }
            Ok(MenuAction::RunDiagnostic) => {
                println!("Iniciando Assistente de Diagnóstico e Reparo...");
                println!("Executando diagnósticos básicos...");
                let _ = seq_execute(
                    executor,
                    vec![
                        "sfc /verifyonly",
                        "dism /online /cleanup-image /checkhealth",
                    ],
                );
                let _ = shutdown_if_enabled(executor, shutdown_enabled);
                println!("\nPressione Enter para continuar...");
                let _ = std::io::stdin().read_line(&mut String::new());
                continue;
            }
            Ok(MenuAction::RunBackup) => {
                run_backup_interactive(executor);
                continue;
            }
            Ok(MenuAction::RunProgramsRestore) => {
                run_restore_interactive(executor);
                continue;
            }
            Ok(MenuAction::RunCommand(cmd_num)) => {
                println!("Executando comando: {}", SHELL[(cmd_num - 1) as usize].0);
                let _ = execute(executor, SHELL[(cmd_num - 1) as usize].1);
                let _ = shutdown_if_enabled(executor, shutdown_enabled);
            }
            Ok(MenuAction::Invalid) | Err(_) => {
                println!("Numero inválido, tente novamente.");
                let _ = execute(executor, "Start-Sleep -Seconds 1");
                continue;
            }
        }

        let _ = execute(executor, "cls");
        comands(SHELL.to_vec());
    }
}

fn run_backup_interactive<E: CommandExecutor>(_executor: &E) {
    println!("\n=== Backup de Perfil e Programas (HD Externo) ===");

    // Detect USB drives
    let runner = crate::services::RealExecutor;
    let drives = match detect_usb_drives(&runner) {
        Ok(d) => d,
        Err(e) => {
            println!("Erro ao detectar drives USB: {}", e);
            println!("\nPressione Enter para continuar...");
            let _ = std::io::stdin().read_line(&mut String::new());
            return;
        }
    };

    if drives.is_empty() {
        println!("Nenhum drive USB detectado. Conecte um HD externo e tente novamente.");
        println!("\nPressione Enter para continuar...");
        let _ = std::io::stdin().read_line(&mut String::new());
        return;
    }

    println!("\nDrives USB detectados:");
    for (i, drive) in drives.iter().enumerate() {
        println!(
            "  {} - {} ({}:) - {:.1} GB livres",
            i + 1,
            drive.label,
            drive.letter,
            drive.free_gb
        );
    }

    println!(
        "\nEscolha o drive (1-{}) ou 0 para cancelar: ",
        drives.len()
    );
    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .expect("Erro ao ler entrada");
    let input = input.trim();

    let choice: usize = match input.parse() {
        Ok(n) if n >= 1 && n <= drives.len() => n,
        _ => {
            println!("Opção inválida ou cancelado.");
            println!("\nPressione Enter para continuar...");
            let _ = std::io::stdin().read_line(&mut String::new());
            return;
        }
    };

    let selected_drive = &drives[choice - 1];
    let username = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());
    let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let backup_path = format!(
        "{}:\\RustWinTool_Backup\\{}\\{}",
        selected_drive.letter, username, timestamp
    );

    println!(
        "\nDrive selecionado: {} ({})",
        selected_drive.label, selected_drive.letter
    );
    println!("Destino: {}", backup_path);
    println!("Espaço livre: {:.1} GB", selected_drive.free_gb);

    println!("\nIniciar backup? (s/N): ");
    let mut confirm = String::new();
    io::stdin()
        .read_line(&mut confirm)
        .expect("Erro ao ler entrada");
    if !confirm.trim().eq_ignore_ascii_case("s") {
        println!("Backup cancelado.");
        println!("\nPressione Enter para continuar...");
        let _ = std::io::stdin().read_line(&mut String::new());
        return;
    }

    // Ask about dry-run
    println!("Executar em modo DRY-RUN (simulação, sem copiar arquivos)? (s/N): ");
    let mut dry_run_input = String::new();
    io::stdin()
        .read_line(&mut dry_run_input)
        .expect("Erro ao ler entrada");
    let dry_run = dry_run_input.trim().eq_ignore_ascii_case("s");

    // Programas instalados (Registro + relatórios reinstaláveis)
    let inventory_programs = ask_yes_no(
        "Incluir inventário de programas instalados (Registro + relatórios)? (S/n)",
        true,
    );
    let winget_export = if inventory_programs {
        ask_yes_no(
            "Exportar manifesto de pacotes via winget quando disponível? (S/n)",
            true,
        )
    } else {
        false
    };

    // Aplicativos portáteis com seleção por pasta
    println!("\nPastas de aplicativos portáteis detectadas:");
    let default_folders = BackupConfig::default().resolved_portable_folders();
    for (i, folder) in default_folders.iter().enumerate() {
        println!(
            "  {} - {}{}",
            i + 1,
            folder,
            if Path::new(folder).is_dir() {
                ""
            } else {
                " (não encontrada)"
            }
        );
    }
    println!("Copiar quais pastas? (números separados por vírgula, Enter = todas, 0 = nenhuma): ");
    let mut selection = String::new();
    io::stdin()
        .read_line(&mut selection)
        .expect("Erro ao ler entrada");

    let portable_folders: Vec<String> = match selection.trim() {
        "" => default_folders,
        "0" => Vec::new(),
        picked => picked
            .split(',')
            .filter_map(|n| n.trim().parse::<usize>().ok())
            .filter(|n| *n >= 1 && *n <= default_folders.len())
            .map(|n| default_folders[n - 1].clone())
            .collect(),
    };

    let config = BackupConfig {
        dry_run,
        folders: BackupConfig::default().folders,
        inventory_programs,
        winget_export,
        portable_folders,
    };

    if dry_run {
        print_backup_plan(&config, selected_drive);
    }

    println!(
        "\nIniciando backup{}...",
        if dry_run { " (DRY-RUN)" } else { "" }
    );
    let start = std::time::Instant::now();

    match run_full_backup(&runner, selected_drive, &config) {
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
            let _ = log_backup_complete(&selected_drive.letter, &stats, dry_run);
        }
        Err(e) => {
            println!("\nErro durante o backup: {}", e);
            let stats = crate::backup::BackupStats::default();
            let _ = log_backup_complete(&selected_drive.letter, &stats, dry_run);
        }
    }

    println!("\nPressione Enter para continuar...");
    let _ = std::io::stdin().read_line(&mut String::new());
}

/// Pergunta de confirmação com default configurável (mesmo estilo `(S/n)` do menu).
fn ask_yes_no(prompt: &str, default_yes: bool) -> bool {
    println!("{}: ", prompt);
    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .expect("Erro ao ler entrada");
    match input.trim().to_lowercase().as_str() {
        "" => default_yes,
        "s" | "sim" | "y" => true,
        _ => false,
    }
}

/// Resumo do que a simulação de backup detectou.
fn print_backup_plan(config: &BackupConfig, drive: &crate::backup::UsbDrive) {
    println!("\n=== Simulação (DRY-RUN) ===");

    if config.inventory_programs {
        let programs = crate::programs::collect_installed_programs();
        let (system, user) = crate::programs::count_by_scope(&programs);
        println!(
            "Programas detectados: {} ({} do usuário, {} do sistema)",
            programs.len(),
            user,
            system
        );
    } else {
        println!("Inventário de programas: desativado");
    }

    let folders = config.resolved_portable_folders();
    let estimated =
        crate::programs::estimate_portable_size(&folders) as f64 / (1024.0 * 1024.0 * 1024.0);
    println!(
        "Pastas portáteis: {} (estimado {:.2} GB)",
        folders.len(),
        estimated
    );
    println!(
        "Espaço livre no drive {}: {:.1} GB",
        drive.letter, drive.free_gb
    );
}

/// Menu interativo de restauração: lista snapshots, programas catalogados e
/// restaura portáteis/perfil para o destino escolhido.
fn run_restore_interactive<E: CommandExecutor>(_executor: &E) {
    println!("\n=== Restauração de Programas (HD Externo) ===");

    let mut snapshots: Vec<(String, crate::restore::SnapshotInfo)> = Vec::new();
    for letter in ('A'..='Z').map(|c| c.to_string()) {
        if !Path::new(&format!("{}:\\", letter)).exists() {
            continue;
        }
        if let Ok(found) = crate::restore::list_snapshots(&letter) {
            snapshots.extend(found.into_iter().map(|s| (letter.clone(), s)));
        }
    }
    snapshots.sort_by(|a, b| b.1.timestamp.cmp(&a.1.timestamp));

    if snapshots.is_empty() {
        println!("Nenhum backup encontrado nos drives conectados.");
        println!("\nPressione Enter para continuar...");
        let _ = std::io::stdin().read_line(&mut String::new());
        return;
    }

    println!("\nSnapshots disponíveis:");
    for (i, (letter, snapshot)) in snapshots.iter().enumerate() {
        println!(
            "  {} - drive {} | {} | {} programas | {} portáteis | {:.1} MB",
            i + 1,
            letter,
            snapshot.timestamp,
            snapshot.programs.len(),
            snapshot.portable_apps.len(),
            snapshot.size_bytes as f64 / (1024.0 * 1024.0)
        );
    }
    println!(
        "Escolha o snapshot (1-{}) ou 0 para cancelar: ",
        snapshots.len()
    );

    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .expect("Erro ao ler entrada");
    let choice: usize = match input.trim().parse() {
        Ok(n) if n >= 1 && n <= snapshots.len() => n,
        _ => {
            println!("Opção inválida ou cancelado.");
            println!("\nPressione Enter para continuar...");
            let _ = std::io::stdin().read_line(&mut String::new());
            return;
        }
    };

    let (letter, snapshot) = &snapshots[choice - 1];
    println!("\nSnapshot: {} ({}:)", snapshot.timestamp, letter);
    for program in &snapshot.programs {
        println!(
            "  - {} [{}]{}",
            program.name,
            program.scope.as_str(),
            program
                .version
                .as_ref()
                .map(|v| format!(" v{}", v))
                .unwrap_or_default()
        );
    }
    if !snapshot.profile_folders.is_empty() {
        println!("\nPastas de perfil: {:?}", snapshot.profile_folders);
    }
    if !snapshot.portable_apps.is_empty() {
        println!("Aplicativos portáteis: {:?}", snapshot.portable_apps);
    }

    if let Some(script) = crate::restore::reinstall_script_path(&snapshot.path) {
        println!("\nScript de reinstalação disponível: {}", script.display());
        if ask_yes_no(
            "Exibir as instruções/script no terminal agora? (s/N)",
            false,
        ) && let Ok(content) = std::fs::read_to_string(&script)
        {
            println!("{}", content);
        }
    }

    let restore_portable = !snapshot.portable_apps.is_empty()
        && ask_yes_no("Restaurar aplicativos portáteis? (s/N)", false);
    if restore_portable {
        println!("Destino dos aplicativos portáteis (Enter = %USERPROFILE%): ");
        let mut dest = String::new();
        io::stdin()
            .read_line(&mut dest)
            .expect("Erro ao ler entrada");
        let dest = crate::backup::expand_env(if dest.trim().is_empty() {
            "%USERPROFILE%"
        } else {
            dest.trim()
        });

        let stats = crate::restore::restore_portable(&snapshot.path, Path::new(&dest), &[], false);
        match stats {
            Ok(stats) => {
                println!(
                    "  Copiados: {} | Ignorados: {} | Falhas: {}",
                    stats.copied_files, stats.skipped_unchanged, stats.failed_files
                );
                crate::restore::log_restore_summary(&snapshot.path, &stats, false);
            }
            Err(e) => println!("  Erro ao restaurar portáteis: {}", e),
        }
    }

    let restore_profile = !snapshot.profile_folders.is_empty()
        && ask_yes_no("Restaurar pastas de perfil? (s/N)", false);
    if restore_profile {
        println!("Destino das pastas de perfil (Enter = %USERPROFILE%): ");
        let mut dest = String::new();
        io::stdin()
            .read_line(&mut dest)
            .expect("Erro ao ler entrada");
        let dest = crate::backup::expand_env(if dest.trim().is_empty() {
            "%USERPROFILE%"
        } else {
            dest.trim()
        });

        let stats = crate::restore::restore_profile(&snapshot.path, Path::new(&dest), false);
        match stats {
            Ok(stats) => {
                println!(
                    "  Copiados: {} | Ignorados: {} | Falhas: {}",
                    stats.copied_files, stats.skipped_unchanged, stats.failed_files
                );
                crate::restore::log_restore_summary(&snapshot.path, &stats, false);
            }
            Err(e) => println!("  Erro ao restaurar perfil: {}", e),
        }
    }

    println!("\nPressione Enter para continuar...");
    let _ = std::io::stdin().read_line(&mut String::new());
}
