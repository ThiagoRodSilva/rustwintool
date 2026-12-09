use crate::services::{execute, comands, seq_execute, shutdown_if_enabled};
use crate::shell::SHELL;
use std::io;

pub fn ui_main() {
    let mut shutdown_enabled = false;

    loop {
        execute("cls");
        println!("RustWinTool");
        println!("----------------");

        println!("0 - Desligar PC após comando: {}", if shutdown_enabled { "LIGADO" } else { "DESLIGADO" });
        println!("----------------");

        let mut n: u8 = 1;
        for i in SHELL{
            println!("{} - {}", n, i.0);
            n += 1;
        }

        println!("Digite (S) para sair.");
        println!("Execute esse comando em outro terminal para configurações mais avançadas: irm christitus.com/win | iex");
        println!("----------------");
        println!("Para usar os comandos de reparo do Windows, digite (R) e pressione Enter.");
        println!("----------------");
        println!("Escolha um comando: ");
        let mut r_user = String::new();

        io::stdin()
            .read_line(&mut r_user)
            .expect("Numero inválido");

        let input = r_user.trim();

        if input == "S" || input == "s" {
            println!("Saindo...");
            break;
        }

        if input == "0" {
            shutdown_enabled = !shutdown_enabled;
            println!("Shutdown após comando: {}", if shutdown_enabled { "ATIVADO" } else { "DESATIVADO" });
            execute("Start-Sleep -Seconds 1");
            continue;
        }

        if input == "R" || input == "r" {
            println!("Executando comandos sequenciais...");
            seq_execute(
                vec![
                    ("sfc /scannow"),
                    ("dism /online /cleanup-image /restorehealth"),
                    ("Repair-WindowsImage -Online -RestoreHealth"),
                ]
            );
            shutdown_if_enabled(shutdown_enabled);
            continue;
        }

        let n_input: u8 = match input.parse() {
            Ok(v) => v,
            Err(_) => {
                println!("Numero inválido, tente novamente.");
                execute("Start-Sleep -Seconds 1");
                continue;
            }
        };

        if n_input >= 1 && n_input <= n {
            println!("Executando comando: {}", SHELL[(n_input - 1) as usize].0);
            execute(SHELL[(n_input - 1) as usize].1);
            shutdown_if_enabled(shutdown_enabled);
        } else {
            println!("Numero inválido, tente novamente.");
            execute("Start-Sleep -Seconds 1");
            continue;
        }

        execute("cls");
        comands(SHELL.to_vec());
    }
    
}
