use rustwintool::services::{seq_execute, shutdown_if_enabled, test_utils::MockExecutor};

#[test]
fn seq_execute_calls_each_command_in_order() {
    let executor = MockExecutor::new();
    let commands = vec!["cmd1", "cmd2", "cmd3"];
    
    let result = seq_execute(&*executor, commands);
    
    assert!(result.is_ok());
    let calls = executor.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], "cmd1");
    assert_eq!(calls[1], "cmd2");
    assert_eq!(calls[2], "cmd3");
}

#[test]
fn seq_execute_empty_vec_makes_no_calls() {
    let executor = MockExecutor::new();
    
    let result = seq_execute(&*executor, vec![]);
    
    assert!(result.is_ok());
    assert!(executor.calls.lock().unwrap().is_empty());
}

#[test]
fn shutdown_if_enabled_true_calls_shutdown() {
    let executor = MockExecutor::new();
    
    let result = shutdown_if_enabled(&*executor, true);
    
    assert!(result.is_ok());
    let calls = executor.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0], "shutdown /s /t 0");
}

#[test]
fn shutdown_if_enabled_false_makes_no_call() {
    let executor = MockExecutor::new();
    
    let result = shutdown_if_enabled(&*executor, false);
    
    assert!(result.is_ok());
    assert!(executor.calls.lock().unwrap().is_empty());
}

#[test]
fn comands_returns_hashmap_with_entries() {
    use rustwintool::services::comands;
    let input = vec![("desc1", "cmd1"), ("desc2", "cmd2")];
    
    let result = comands(input);
    
    assert_eq!(result.len(), 2);
    assert_eq!(result.get("desc1"), Some(&"cmd1".to_string()));
    assert_eq!(result.get("desc2"), Some(&"cmd2".to_string()));
}