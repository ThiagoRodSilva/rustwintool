use std::collections::HashMap;
use std::process::Command;

pub trait CommandExecutor: Send + Sync {
    fn execute(&self, command: &str) -> Result<(), std::io::Error>;
}

pub struct RealExecutor;
impl CommandExecutor for RealExecutor {
    fn execute(&self, command: &str) -> Result<(), std::io::Error> {
        Command::new("powershell.exe")
            .args(&["/C", command])
            .status()?;
        Ok(())
    }
}

pub fn comands(cmd: Vec<(&str, &str)>) -> HashMap<String, String> {
    let mut comands: HashMap<String, String> = HashMap::new();
    for (command, execution) in cmd {
        comands.insert(command.into(), execution.into());
    }
    comands
}

pub fn execute<E: CommandExecutor>(executor: &E, command: &str) -> Result<(), std::io::Error> {
    executor.execute(command)
}

pub fn seq_execute<E: CommandExecutor>(executor: &E, commands: Vec<&str>) -> Result<(), std::io::Error> {
    for command in commands {
        executor.execute(command)?;
    }
    Ok(())
}

pub fn shutdown_if_enabled<E: CommandExecutor>(executor: &E, enabled: bool) -> Result<(), std::io::Error> {
    if enabled {
        executor.execute("shutdown /s /t 0")?;
    }
    Ok(())
}

pub mod test_utils {
    use super::*;
    use std::sync::{Arc, Mutex};

    pub struct MockExecutor {
        pub calls: Mutex<Vec<String>>,
    }

    impl MockExecutor {
        pub fn new() -> Arc<Self> {
            Arc::new(MockExecutor {
                calls: Mutex::new(Vec::new()),
            })
        }
    }

    impl CommandExecutor for MockExecutor {
        fn execute(&self, command: &str) -> Result<(), std::io::Error> {
            self.calls.lock().unwrap().push(command.to_string());
            Ok(())
        }
    }
}