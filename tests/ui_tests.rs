use rustwintool::ui::{MenuAction, ParseError, parse_menu_input};

#[test]
fn parse_menu_input_quit_uppercase() {
    let result = parse_menu_input("S", 5);
    assert_eq!(result, Ok(MenuAction::Quit));
}

#[test]
fn parse_menu_input_quit_lowercase() {
    let result = parse_menu_input("s", 5);
    assert_eq!(result, Ok(MenuAction::Quit));
}

#[test]
fn parse_menu_input_toggle_shutdown() {
    let result = parse_menu_input("0", 5);
    assert_eq!(result, Ok(MenuAction::ToggleShutdown));
}

#[test]
fn parse_menu_input_run_repair_uppercase() {
    let result = parse_menu_input("R", 5);
    assert_eq!(result, Ok(MenuAction::RunRepair));
}

#[test]
fn parse_menu_input_run_repair_lowercase() {
    let result = parse_menu_input("r", 5);
    assert_eq!(result, Ok(MenuAction::RunRepair));
}

#[test]
fn parse_menu_input_run_backup_uppercase() {
    let result = parse_menu_input("B", 5);
    assert_eq!(result, Ok(MenuAction::RunBackup));
}

#[test]
fn parse_menu_input_run_backup_lowercase() {
    let result = parse_menu_input("b", 5);
    assert_eq!(result, Ok(MenuAction::RunBackup));
}

#[test]
fn parse_menu_input_valid_command_number() {
    let result = parse_menu_input("1", 5);
    assert_eq!(result, Ok(MenuAction::RunCommand(1)));

    let result = parse_menu_input("3", 5);
    assert_eq!(result, Ok(MenuAction::RunCommand(3)));

    let result = parse_menu_input("5", 5);
    assert_eq!(result, Ok(MenuAction::RunCommand(5)));
}

#[test]
fn parse_menu_input_out_of_range_returns_invalid() {
    let result = parse_menu_input("0", 5); // 0 is handled as ToggleShutdown, not Invalid
    assert_eq!(result, Ok(MenuAction::ToggleShutdown));

    let result = parse_menu_input("6", 5);
    assert_eq!(result, Ok(MenuAction::Invalid));

    let result = parse_menu_input("100", 5);
    assert_eq!(result, Ok(MenuAction::Invalid));
}

#[test]
fn parse_menu_input_non_numeric_returns_invalid() {
    let result = parse_menu_input("abc", 5);
    assert_eq!(result, Ok(MenuAction::Invalid));

    let result = parse_menu_input("1a", 5);
    assert_eq!(result, Ok(MenuAction::Invalid));

    let result = parse_menu_input("!", 5);
    assert_eq!(result, Ok(MenuAction::Invalid));
}

#[test]
fn parse_menu_input_empty_returns_error() {
    let result = parse_menu_input("", 5);
    assert_eq!(result, Err(ParseError::EmptyInput));

    let result = parse_menu_input("   ", 5);
    assert_eq!(result, Err(ParseError::EmptyInput));
}

#[test]
fn parse_menu_input_whitespace_trimmed() {
    let result = parse_menu_input("  S  ", 5);
    assert_eq!(result, Ok(MenuAction::Quit));

    let result = parse_menu_input("  2  ", 5);
    assert_eq!(result, Ok(MenuAction::RunCommand(2)));
}
