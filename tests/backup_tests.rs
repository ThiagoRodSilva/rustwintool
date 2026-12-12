use rustwintool::backup::{BackupConfig, BackupStats, copy_folder_incremental, detect_usb_drives};
use rustwintool::services::{CommandResult, test_utils::MockRunner};
use std::fs;
use std::io::Write;
use std::sync::Arc;
use tempfile::tempdir;

fn mock_runner_with_usb_drives() -> Arc<MockRunner> {
    let runner = MockRunner::new();
    let json_output = r#"[
        {
            "DriveLetter": "E",
            "FileSystemLabel": "BackupDrive",
            "SizeRemaining": 107374182400
        },
        {
            "DriveLetter": "F",
            "FileSystemLabel": "ExternalHDD",
            "SizeRemaining": 536870912000
        }
    ]"#;
    runner.with_result(
        "Get-Disk | Where-Object { $_.BusType -eq 'USB' } | Get-Partition | Get-Volume | Where-Object { $_.DriveLetter } | Select-Object DriveLetter, FileSystemLabel, SizeRemaining | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: json_output.to_string(), stderr: String::new() }
    )
}

#[test]
fn test_detect_usb_drives() {
    let runner = mock_runner_with_usb_drives();
    let drives = detect_usb_drives(&*runner).expect("Should detect drives");

    assert_eq!(drives.len(), 2);
    assert_eq!(drives[0].letter, "E");
    assert_eq!(drives[0].label, "BackupDrive");
    assert!((drives[0].free_gb - 100.0).abs() < 0.1);
    assert_eq!(drives[1].letter, "F");
    assert_eq!(drives[1].label, "ExternalHDD");
    assert!((drives[1].free_gb - 500.0).abs() < 0.1);
}

#[test]
fn test_detect_usb_drives_empty() {
    let runner = MockRunner::new();
    runner.with_result(
        "Get-Disk | Where-Object { $_.BusType -eq 'USB' } | Get-Partition | Get-Volume | Where-Object { $_.DriveLetter } | Select-Object DriveLetter, FileSystemLabel, SizeRemaining | ConvertTo-Json -Depth 3",
        CommandResult { exit_code: 0, stdout: "[]".to_string(), stderr: String::new() }
    );

    let drives = detect_usb_drives(&*runner).expect("Should return empty");
    assert!(drives.is_empty());
}

#[test]
fn test_backup_config_default() {
    let config = BackupConfig::default();
    assert!(!config.dry_run);
    assert_eq!(config.folders.len(), 8);
    assert!(config.folders.contains(&"Desktop".to_string()));
    assert!(config.folders.contains(&"Documents".to_string()));
    assert!(config.folders.contains(&".ssh".to_string()));
}

#[test]
fn test_incremental_copy_idempotent() {
    let temp_dir = tempdir().expect("create temp dir");
    let src_dir = temp_dir.path().join("source");
    let dst_dir = temp_dir.path().join("dest");
    let backup_root = temp_dir.path().join("backup_root");
    fs::create_dir_all(&src_dir).expect("create src");
    fs::create_dir_all(&backup_root).expect("create backup root");

    // Create a test file
    let test_file = src_dir.join("test.txt");
    let mut file = fs::File::create(&test_file).expect("create test file");
    file.write_all(b"Hello, World!").expect("write test file");
    file.flush().expect("flush");

    let mut stats = BackupStats::default();

    // First copy
    copy_folder_incremental(
        &src_dir.parent().unwrap(),
        src_dir.file_name().unwrap().to_str().unwrap(),
        &dst_dir,
        &mut stats,
        &backup_root,
        false,
    )
    .expect("first copy");

    assert_eq!(stats.copied_files, 1);
    assert_eq!(stats.skipped_unchanged, 0);
    assert_eq!(stats.failed_files, 0);
    assert_eq!(stats.copied_bytes, 13);

    // Second copy (should be idempotent)
    let mut stats2 = BackupStats::default();
    copy_folder_incremental(
        &src_dir.parent().unwrap(),
        src_dir.file_name().unwrap().to_str().unwrap(),
        &dst_dir,
        &mut stats2,
        &backup_root,
        false,
    )
    .expect("second copy");

    assert_eq!(stats2.copied_files, 0);
    assert_eq!(stats2.skipped_unchanged, 1);
    assert_eq!(stats2.failed_files, 0);
    assert_eq!(stats2.copied_bytes, 0);

    // Modify the file and copy again
    let mut file = fs::File::create(&test_file).expect("recreate test file");
    file.write_all(b"Modified content").expect("write modified");
    file.flush().expect("flush");

    let mut stats3 = BackupStats::default();
    copy_folder_incremental(
        &src_dir.parent().unwrap(),
        src_dir.file_name().unwrap().to_str().unwrap(),
        &dst_dir,
        &mut stats3,
        &backup_root,
        false,
    )
    .expect("third copy after modify");

    assert_eq!(stats3.copied_files, 1);
    assert_eq!(stats3.skipped_unchanged, 0);
    assert_eq!(stats3.failed_files, 0);
    assert_eq!(stats3.copied_bytes, 16);
}

#[test]
fn test_dry_run_no_files_created() {
    let temp_dir = tempdir().expect("create temp dir");
    let src_dir = temp_dir.path().join("source");
    let dst_dir = temp_dir.path().join("dest");
    let backup_root = temp_dir.path().join("backup_root");
    fs::create_dir_all(&src_dir).expect("create src");
    fs::create_dir_all(&backup_root).expect("create backup root");

    // Create a test file
    let test_file = src_dir.join("test.txt");
    let mut file = fs::File::create(&test_file).expect("create test file");
    file.write_all(b"Hello, World!").expect("write test file");
    file.flush().expect("flush");

    let mut stats = BackupStats::default();
    copy_folder_incremental(
        &src_dir.parent().unwrap(),
        src_dir.file_name().unwrap().to_str().unwrap(),
        &dst_dir,
        &mut stats,
        &backup_root,
        true,
    )
    .expect("dry run");

    // In dry-run, files are counted but not created
    assert_eq!(stats.copied_files, 1);
    assert_eq!(stats.copied_bytes, 13);

    // Destination should not exist
    assert!(!dst_dir.join("source").join("test.txt").exists());
}

#[test]
fn test_symlink_skipped() {
    let temp_dir = tempdir().expect("create temp dir");
    let src_dir = temp_dir.path().join("source");
    let dst_dir = temp_dir.path().join("dest");
    let backup_root = temp_dir.path().join("backup_root");
    fs::create_dir_all(&src_dir).expect("create src");
    fs::create_dir_all(&backup_root).expect("create backup root");

    // Create a regular file
    let regular_file = src_dir.join("regular.txt");
    fs::write(&regular_file, "regular").expect("write regular");

    // Try to create a symlink (junction on Windows) - may fail due to permissions
    let symlink_file = src_dir.join("symlink.txt");
    let symlink_created = {
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(&regular_file, &symlink_file).is_ok()
        }
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(&regular_file, &symlink_file).is_ok()
        }
    };

    let mut stats = BackupStats::default();
    copy_folder_incremental(
        &src_dir.parent().unwrap(),
        src_dir.file_name().unwrap().to_str().unwrap(),
        &dst_dir,
        &mut stats,
        &backup_root,
        false,
    )
    .expect("copy with symlink");

    // Regular file should always be copied
    assert_eq!(stats.copied_files, 1);

    // If symlink was created, it should be skipped (counted as failed)
    if symlink_created {
        assert_eq!(stats.failed_files, 1);
        assert!(!dst_dir.join("source").join("symlink.txt").exists());
    } else {
        // Symlink couldn't be created due to permissions, just verify regular file copied
        assert_eq!(stats.failed_files, 0);
    }
}
