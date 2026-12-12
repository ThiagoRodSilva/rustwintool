use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub trait CommandExecutor: Send + Sync {
    fn execute(&self, command: &str) -> Result<(), std::io::Error>;
}

pub struct RealExecutor;
impl CommandExecutor for RealExecutor {
    fn execute(&self, command: &str) -> Result<(), std::io::Error> {
        Command::new("powershell.exe")
            .args(["/C", command])
            .status()?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct CommandResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub trait CommandRunner: CommandExecutor {
    fn run_captured(
        &self,
        command: &str,
        timeout_secs: u64,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<CommandResult, std::io::Error>;
}

impl CommandRunner for RealExecutor {
    fn run_captured(
        &self,
        command: &str,
        timeout_secs: u64,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<CommandResult, std::io::Error> {
        let mut child = Command::new("powershell.exe")
            .args(["/C", command])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdout = child.stdout.take().expect("stdout not captured");
        let stderr = child.stderr.take().expect("stderr not captured");

        let mut stdout_buf = String::new();
        let mut stderr_buf = String::new();

        let mut stdout_reader = BufReader::new(stdout);
        let mut stderr_reader = BufReader::new(stderr);

        let mut stdout_line = String::new();
        let mut stderr_line = String::new();

        let start = std::time::Instant::now();
        let timeout = Duration::from_secs(timeout_secs);

        loop {
            if start.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("command timed out after {} seconds", timeout_secs),
                ));
            }

            let mut made_progress = false;

            if stdout_reader.read_line(&mut stdout_line).unwrap_or(0) > 0 {
                let line = stdout_line.trim_end_matches(['\r', '\n']).to_string();
                on_line(&line);
                stdout_buf.push_str(&line);
                stdout_buf.push('\n');
                stdout_line.clear();
                made_progress = true;
            }

            if stderr_reader.read_line(&mut stderr_line).unwrap_or(0) > 0 {
                let line = stderr_line.trim_end_matches(['\r', '\n']).to_string();
                on_line(&line);
                stderr_buf.push_str(&line);
                stderr_buf.push('\n');
                stderr_line.clear();
                made_progress = true;
            }

            match child.try_wait() {
                Ok(Some(status)) => {
                    let exit_code = status.code().unwrap_or(-1);
                    return Ok(CommandResult {
                        exit_code,
                        stdout: stdout_buf,
                        stderr: stderr_buf,
                    });
                }
                Ok(None) => {
                    if !made_progress {
                        thread::sleep(Duration::from_millis(10));
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

pub fn comands(cmd: Vec<(&str, &str)>) -> HashMap<String, String> {
    let mut comands: HashMap<String, String> = HashMap::new();
    for (command, execution) in cmd {
        comands.insert(command.into(), execution.into());
    }
    comands
}

pub fn execute<E: CommandExecutor + ?Sized>(
    executor: &E,
    command: &str,
) -> Result<(), std::io::Error> {
    executor.execute(command)
}

pub fn seq_execute<E: CommandExecutor + ?Sized>(
    executor: &E,
    commands: Vec<&str>,
) -> Result<(), std::io::Error> {
    for command in commands {
        executor.execute(command)?;
    }
    Ok(())
}

pub fn shutdown_if_enabled<E: CommandExecutor + ?Sized>(
    executor: &E,
    enabled: bool,
) -> Result<(), std::io::Error> {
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

    pub struct MockRunner {
        pub calls: Mutex<Vec<String>>,
        pub captured_results: Mutex<std::collections::HashMap<String, CommandResult>>,
    }

    impl MockRunner {
        pub fn new() -> Arc<Self> {
            Arc::new(MockRunner {
                calls: Mutex::new(Vec::new()),
                captured_results: Mutex::new(std::collections::HashMap::new()),
            })
        }

        pub fn with_result(self: &Arc<Self>, command: &str, result: CommandResult) -> Arc<Self> {
            self.captured_results
                .lock()
                .unwrap()
                .insert(command.to_string(), result);
            self.clone()
        }
    }

    impl CommandExecutor for MockRunner {
        fn execute(&self, command: &str) -> Result<(), std::io::Error> {
            self.calls.lock().unwrap().push(command.to_string());
            Ok(())
        }
    }

    impl CommandRunner for MockRunner {
        fn run_captured(
            &self,
            command: &str,
            _timeout_secs: u64,
            on_line: &mut dyn FnMut(&str),
        ) -> Result<CommandResult, std::io::Error> {
            self.calls.lock().unwrap().push(command.to_string());

            if let Some(result) = self.captured_results.lock().unwrap().get(command) {
                for line in result.stdout.lines() {
                    on_line(line);
                }
                for line in result.stderr.lines() {
                    on_line(line);
                }
                return Ok(result.clone());
            }

            Ok(CommandResult {
                exit_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }
}
