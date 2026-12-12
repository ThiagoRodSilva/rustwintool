use crate::backup::{BackupConfig, detect_usb_drives, run_full_backup};
use crate::logging::log_backup_complete;
use crate::services::{
    CommandExecutor, RealExecutor, comands, execute, seq_execute, shutdown_if_enabled,
};
use crate::shell::SHELL;
use std::io;

#[derive(Debug, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    ToggleShutdown,
    RunRepair,
    RunDiagnostic,
    RunBackup,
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

    let config = BackupConfig {
        dry_run,
        ..Default::default()
    };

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
