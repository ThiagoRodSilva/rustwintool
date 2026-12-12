use rustwintool::shell::SHELL;

#[test]
fn shell_entries_have_non_empty_description_and_command() {
    for (desc, cmd) in SHELL {
        assert!(!desc.is_empty(), "Description should not be empty");
        assert!(!cmd.is_empty(), "Command should not be empty");
    }
}

#[test]
fn shell_has_no_duplicate_descriptions() {
    let mut seen = std::collections::HashSet::new();
    for (desc, _) in SHELL {
        assert!(seen.insert(desc), "Duplicate description: {}", desc);
    }
}

#[test]
fn shell_contains_expected_core_commands() {
    let descriptions: Vec<&str> = SHELL.iter().map(|(d, _)| *d).collect();

    assert!(
        descriptions.iter().any(|d| d.contains("sfc")),
        "Missing sfc"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("chkdsk")),
        "Missing chkdsk"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("DISM")),
        "Missing DISM"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("Winsock")),
        "Missing Winsock reset"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("TCP/IP")),
        "Missing TCP/IP reset"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("DNS")),
        "Missing DNS flush"
    );
    assert!(
        descriptions.iter().any(|d| d.contains("Winget")),
        "Missing Winget"
    );
}
