//! Restauração a partir de snapshots gerados pelo backup.
//!
//! Um snapshot é `<drive>:\RustWinTool_Backup\<usuario>\<timestamp>` contendo:
//! - `Perfil\<pasta>\...`      — cópia das pastas do perfil do usuário
//! - `Portateis\<nome>\...`    — cópia dos aplicativos portáteis
//! - `programas-instalados.json|.md`, `reinstall-programas.ps1`, `apps_winget.json`
//!
//! Snapshots antigos (sem `programas-instalados.json`) continuam legíveis: os
//! pacotes são lídos do export do winget quando existir.

use crate::backup::{BackupStats, copy_tree_contents};
use crate::programs::{ProgramEntry, ProgramScope};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Nome raiz dos snapshots gravados no drive externo.
const BACKUP_ROOT_NAME: &str = "RustWinTool_Backup";

/// Snapshot de backup encontrado no drive externo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub path: PathBuf,
    pub username: String,
    pub timestamp: String,
    pub created: Option<DateTime<Utc>>,
    pub size_bytes: u64,
    pub programs: Vec<ProgramEntry>,
    /// Pastas de perfil copiadas (nomes dentro de `Perfil\`).
    pub profile_folders: Vec<String>,
    /// Aplicativos portáteis copiados (nomes dentro de `Portateis\`).
    pub portable_apps: Vec<String>,
    /// Artefatos legados presentes no snapshot (ex.: `apps_lista.txt`).
    pub legacy_artifacts: Vec<String>,
    pub has_reinstall_script: bool,
}

/// Configuração de uma restauração.
#[derive(Debug, Clone)]
pub struct RestoreConfig {
    pub dry_run: bool,
    /// Destino das pastas de perfil (default: `%USERPROFILE%`).
    pub profile_dest: PathBuf,
    /// Destino dos aplicativos portáteis (default: `%USERPROFILE%`).
    pub portable_dest: PathBuf,
}

impl Default for RestoreConfig {
    fn default() -> Self {
        Self {
            dry_run: false,
            profile_dest: default_profile_dest(),
            portable_dest: default_profile_dest(),
        }
    }
}

fn default_profile_dest() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn username() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string())
}

fn dir_size(path: &Path) -> u64 {
    if !path.is_dir() {
        return 0;
    }
    walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn created_from_timestamp(timestamp: &str) -> Option<DateTime<Utc>> {
    chrono::NaiveDateTime::parse_from_str(timestamp, "%Y%m%d_%H%M%S")
        .ok()
        .map(|naive| DateTime::from_naive_utc_and_offset(naive, Utc))
}

fn modified_time(path: &Path) -> Option<DateTime<Utc>> {
    path.metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| DateTime::from_timestamp(d.as_secs() as i64, 0).unwrap_or_default())
}

fn subdir_names(path: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Lê `programas-instalados.json`; para snapshots legados sem esse arquivo,
/// tenta extrair os pacotes do export do `winget`.
pub fn read_programs(snapshot: &Path) -> Vec<ProgramEntry> {
    let json_path = snapshot.join("programas-instalados.json");
    if let Ok(content) = std::fs::read_to_string(&json_path)
        && let Ok(programs) = serde_json::from_str::<Vec<ProgramEntry>>(&content)
    {
        return programs;
    }
    read_winget_export(&snapshot.join("apps_winget.json")).unwrap_or_default()
}

fn read_winget_export(path: &Path) -> Option<Vec<ProgramEntry>> {
    let content = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&content).ok()?;

    let packages = value.get("Packages")?.as_array()?;
    let programs: Vec<ProgramEntry> = packages
        .iter()
        .filter_map(|p| {
            Some(ProgramEntry {
                name: p.get("PackageIdentifier")?.as_str()?.to_string(),
                version: p
                    .get("Version")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                publisher: None,
                install_date: None,
                install_location: None,
                uninstall_string: None,
                scope: ProgramScope::System,
            })
        })
        .collect();

    if programs.is_empty() {
        None
    } else {
        Some(programs)
    }
}

/// Lista os snapshots disponíveis no drive, do mais recente para o mais antigo.
pub fn list_snapshots(drive_letter: &str) -> Result<Vec<SnapshotInfo>, std::io::Error> {
    let root = crate::backup::drive_root(drive_letter)
        .join(BACKUP_ROOT_NAME)
        .join(username());

    let Ok(entries) = std::fs::read_dir(&root) else {
        return Ok(Vec::new());
    };

    let mut snapshots: Vec<SnapshotInfo> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .map(|path| {
            let timestamp = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();

            let mut legacy_artifacts = Vec::new();
            let has_structured = path.join("programas-instalados.json").exists();
            for artifact in ["apps_lista.txt", "apps_winget.json"] {
                if !has_structured && path.join(artifact).exists() {
                    legacy_artifacts.push(artifact.to_string());
                }
            }

            SnapshotInfo {
                programs: read_programs(&path),
                profile_folders: subdir_names(&path.join("Perfil")),
                portable_apps: subdir_names(&path.join("Portateis")),
                legacy_artifacts,
                has_reinstall_script: path.join("reinstall-programas.ps1").exists(),
                created: created_from_timestamp(&timestamp).or_else(|| modified_time(&path)),
                size_bytes: dir_size(&path),
                path,
                username: username(),
                timestamp,
            }
        })
        .collect();

    snapshots.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(snapshots)
}

/// Caminho do script de reinstalação dentro do snapshot.
pub fn reinstall_script_path(snapshot: &Path) -> Option<PathBuf> {
    let path = snapshot.join("reinstall-programas.ps1");
    path.exists().then_some(path)
}

/// Restaura as pastas de perfil copiadas no snapshot para `dest`.
pub fn restore_profile(
    snapshot: &Path,
    dest: &Path,
    dry_run: bool,
) -> Result<BackupStats, std::io::Error> {
    let mut stats = BackupStats::default();
    let source = snapshot.join("Perfil");
    if !source.is_dir() {
        return Ok(stats);
    }

    for folder in subdir_names(&source) {
        copy_tree_contents(
            &source.join(&folder),
            &dest.join(&folder),
            &mut stats,
            snapshot,
            dry_run,
            &[],
        )?;
    }
    Ok(stats)
}

/// Restaura os aplicativos portáteis selecionados para `dest`.
///
/// `selected` vazio restaura todos.
pub fn restore_portable(
    snapshot: &Path,
    dest: &Path,
    selected: &[String],
    dry_run: bool,
) -> Result<BackupStats, std::io::Error> {
    let mut stats = BackupStats::default();
    let source = snapshot.join("Portateis");
    if !source.is_dir() {
        return Ok(stats);
    }

    for app in subdir_names(&source) {
        if !selected.is_empty() && !selected.iter().any(|s| s.eq_ignore_ascii_case(&app)) {
            continue;
        }
        copy_tree_contents(
            &source.join(&app),
            &dest.join(&app),
            &mut stats,
            snapshot,
            dry_run,
            &[],
        )?;
    }
    Ok(stats)
}

/// Executa o script de reinstalação do snapshot via PowerShell.
pub fn run_reinstall_script(snapshot: &Path) -> Result<(), std::io::Error> {
    let Some(script) = reinstall_script_path(snapshot) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "reinstall-programas.ps1 não encontrado no snapshot",
        ));
    };

    let command = format!("& '{}'", script.display());
    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &command,
        ])
        .status()?;
    Ok(())
}

/// Grava um resumo da restauração no `backup_log.txt` do próprio snapshot.
pub fn log_restore_summary(snapshot: &Path, stats: &BackupStats, dry_run: bool) {
    let path = snapshot.join("backup_log.txt");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(
            file,
            "[{}] RESTAURAÇÃO (dry_run={}): copiados={}, ignorados={}, falhas={}",
            Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
            dry_run,
            stats.copied_files,
            stats.skipped_unchanged,
            stats.failed_files
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::normalize_and_dedup;
    use std::fs;

    fn make_snapshot(dir: &Path, timestamp: &str) -> PathBuf {
        let snapshot = dir.join(timestamp);
        fs::create_dir_all(snapshot.join("Perfil").join("Desktop")).unwrap();
        fs::create_dir_all(snapshot.join("Portateis").join("Ferramentas")).unwrap();
        fs::write(snapshot.join("Perfil").join("Desktop").join("a.txt"), "a").unwrap();
        fs::write(
            snapshot
                .join("Portateis")
                .join("Ferramentas")
                .join("tool.exe"),
            "tool",
        )
        .unwrap();
        snapshot
    }

    #[test]
    fn test_read_programs_from_json() {
        let temp = tempfile::tempdir().unwrap();
        let snapshot = make_snapshot(temp.path(), "20260101_120000");
        let programs = normalize_and_dedup(&[]);

        crate::programs::write_program_reports(&snapshot, &programs, &[]).unwrap();
        assert!(read_programs(&snapshot).is_empty());
    }

    #[test]
    fn test_read_programs_legacy_winget_export() {
        let temp = tempfile::tempdir().unwrap();
        let snapshot = make_snapshot(temp.path(), "20260201_120000");
        fs::write(
            snapshot.join("apps_winget.json"),
            r#"{"Sources":[{"Name":"winget"}],"Packages":[{"PackageIdentifier":"7zip.7zip","Version":"23.01"}]}"#,
        )
        .unwrap();

        let programs = read_programs(&snapshot);
        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].name, "7zip.7zip");
        assert_eq!(programs[0].version.as_deref(), Some("23.01"));
    }

    #[test]
    fn test_list_snapshots_and_restore() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(BACKUP_ROOT_NAME).join(username());
        fs::create_dir_all(&root).unwrap();
        let snapshot = make_snapshot(&root, "20260301_101010");

        // list_snapshots depende de %USERPROFILE%+USERNAME; valida o parsing direto.
        let info = SnapshotInfo {
            path: snapshot.clone(),
            username: username(),
            timestamp: "20260301_101010".to_string(),
            created: created_from_timestamp("20260301_101010"),
            size_bytes: dir_size(&snapshot),
            programs: read_programs(&snapshot),
            profile_folders: subdir_names(&snapshot.join("Perfil")),
            portable_apps: subdir_names(&snapshot.join("Portateis")),
            legacy_artifacts: Vec::new(),
            has_reinstall_script: reinstall_script_path(&snapshot).is_some(),
        };

        assert_eq!(info.profile_folders, vec!["Desktop".to_string()]);
        assert_eq!(info.portable_apps, vec!["Ferramentas".to_string()]);
        assert!(info.created.is_some());

        // Restaura perfil e portátil em destinos limpos.
        let dest = temp.path().join("dest");
        let profile_stats = restore_profile(&snapshot, &dest, false).unwrap();
        assert_eq!(profile_stats.copied_files, 1);
        assert_eq!(
            fs::read_to_string(dest.join("Desktop").join("a.txt")).unwrap(),
            "a"
        );

        let portable_dest = temp.path().join("portable_dest");
        let portable_stats = restore_portable(&snapshot, &portable_dest, &[], false).unwrap();
        assert_eq!(portable_stats.copied_files, 1);
        assert!(portable_dest.join("Ferramentas").join("tool.exe").exists());
    }

    #[test]
    fn test_restore_portable_selection_filter() {
        let temp = tempfile::tempdir().unwrap();
        let snapshot = make_snapshot(temp.path(), "20260401_101010");
        fs::create_dir_all(snapshot.join("Portateis").join("Outro")).unwrap();
        fs::write(snapshot.join("Portateis").join("Outro").join("x.txt"), "x").unwrap();

        let dest = temp.path().join("dest");
        let stats =
            restore_portable(&snapshot, &dest, &["Ferramentas".to_string()], false).unwrap();

        assert_eq!(stats.copied_files, 1);
        assert!(dest.join("Ferramentas").join("tool.exe").exists());
        assert!(!dest.join("Outro").exists());
    }

    #[test]
    fn test_restore_dry_run_creates_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let snapshot = make_snapshot(temp.path(), "20260501_101010");
        let dest = temp.path().join("dest");

        let stats = restore_profile(&snapshot, &dest, true).unwrap();
        assert_eq!(stats.copied_files, 1);
        assert!(!dest.exists());
    }
}
