use crate::services::{execute, comands, seq_execute, shutdown_if_enabled, CommandExecutor, RealExecutor};
use crate::shell::SHELL;
use std::io;

#[derive(Debug, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    ToggleShutdown,
    RunRepair,
    RunDiagnostic,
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
        _ => {
            match input.parse::<u8>() {
                Ok(n) if n >= 1 && n <= max_option => Ok(MenuAction::RunCommand(n)),
                _ => Ok(MenuAction::Invalid),
            }
        }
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

        println!("0 - Desligar PC após comando: {}", if shutdown_enabled { "LIGADO" } else { "DESLIGADO" });
        println!("----------------");

        let mut n: u8 = 1;
        for i in SHELL {
            println!("{} - {}", n, i.0);
            n += 1;
        }

        println!("Digite (S) para sair.");
        println!("Execute esse comando em outro terminal para configurações mais avançadas: irm christitus.com/win | iex");
        println!("----------------");
        println!("Para usar os comandos de reparo do Windows, digite (R) e pressione Enter.");
        println!("Para usar o Assistente de Diagnóstico e Reparo, digite (A) e pressione Enter.");
        println!("----------------");
        println!("Escolha um comando: ");
        let mut r_user = String::new();

        io::stdin()
            .read_line(&mut r_user)
            .expect("Numero inválido");

        let input = r_user.trim();

        match parse_menu_input(input, n) {
            Ok(MenuAction::Quit) => {
                println!("Saindo...");
                break;
            }
            Ok(MenuAction::ToggleShutdown) => {
                shutdown_enabled = !shutdown_enabled;
                println!("Shutdown após comando: {}", if shutdown_enabled { "ATIVADO" } else { "DESATIVADO" });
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
                    ]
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
                    ]
                );
                let _ = shutdown_if_enabled(executor, shutdown_enabled);
                println!("\nPressione Enter para continuar...");
                let _ = std::io::stdin().read_line(&mut String::new());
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
