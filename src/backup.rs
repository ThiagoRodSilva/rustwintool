use crate::programs;
use crate::services::CommandRunner;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbDrive {
    pub letter: String,
    pub label: String,
    pub free_gb: f64,
}

/// Pastas portáteis incluídas por padrão no backup.
pub const DEFAULT_PORTABLE_FOLDERS: &[&str] = &[
    "%LocalAppData%\\Programs",
    "%USERPROFILE%\\Desktop\\Programas",
];

// Mantidos como funções para `#[serde(default = ...)]`: um JSON de configuração
// antigo continua carregando, com os mesmos defaults do código.
fn default_inventory() -> bool {
    true
}

fn default_winget() -> bool {
    true
}

fn default_portable_folders() -> Vec<String> {
    DEFAULT_PORTABLE_FOLDERS
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Nomes (ou extensões) de cache/temporário ignorados ao copiar apps portáteis.
const PORTABLE_IGNORED: &[&str] = &[
    "cache",
    "code cache",
    "gpucache",
    "crashpad",
    "temp",
    "logs",
    "incremental_download_cache",
    ".tmp",
    ".log",
    ".cache",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupConfig {
    pub dry_run: bool,
    pub folders: Vec<String>,
    /// Inventário do Registro + relatórios reinstaláveis.
    #[serde(default = "default_inventory")]
    pub inventory_programs: bool,
    /// Exportação do manifesto de pacotes via winget.
    #[serde(default = "default_winget")]
    pub winget_export: bool,
    /// Pastas de aplicativos portáteis (absolutos; aceitam `%VAR%`).
    #[serde(default = "default_portable_folders")]
    pub portable_folders: Vec<String>,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            dry_run: false,
            folders: vec![
                "Desktop".to_string(),
                "Documents".to_string(),
                "Downloads".to_string(),
                "Pictures".to_string(),
                "Videos".to_string(),
                "Music".to_string(),
                "Favorites".to_string(),
                ".ssh".to_string(),
            ],
            inventory_programs: default_inventory(),
            winget_export: default_winget(),
            portable_folders: default_portable_folders(),
        }
    }
}

impl BackupConfig {
    /// Expande `%VAR%` nas pastas portáteis e remove vazias/duplicadas.
    pub fn resolved_portable_folders(&self) -> Vec<String> {
        let mut resolved: Vec<String> = Vec::new();
        for folder in &self.portable_folders {
            let expanded = expand_env(folder);
            if expanded.trim().is_empty() {
                continue;
            }
            if !resolved.iter().any(|f| f.eq_ignore_ascii_case(&expanded)) {
                resolved.push(expanded);
            }
        }
        resolved
    }
}

/// Expande variáveis de ambiente no formato `%VAR%` (equivale a
/// `[Environment]::ExpandEnvironmentVariables`).
pub fn expand_env(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut rest = value;

    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let var = &after[..end];
                match std::env::var(var) {
                    Ok(val) => result.push_str(&val),
                    Err(_) => {
                        result.push('%');
                        result.push_str(var);
                        result.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                result.push('%');
                rest = after;
            }
        }
    }
    result.push_str(rest);
    result
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BackupStats {
    pub copied_files: u64,
    pub skipped_unchanged: u64,
    pub failed_files: u64,
    pub copied_bytes: u64,
}

pub fn detect_usb_drives(runner: &dyn CommandRunner) -> Result<Vec<UsbDrive>, std::io::Error> {
    let command = r#"Get-Disk | Where-Object { $_.BusType -eq 'USB' } | Get-Partition | Get-Volume | Where-Object { $_.DriveLetter } | Select-Object DriveLetter, FileSystemLabel, SizeRemaining | ConvertTo-Json -Depth 3"#;

    let mut lines = Vec::new();
    let _result = runner.run_captured(command, 30, &mut |line| {
        lines.push(line.to_string());
    })?;

    Ok(parse_volumes(&lines.join("\n")))
}

/// Converte a saída JSON de Get-Volume em drives. Aceita objeto único ou array:
/// com um só volume o PowerShell serializa um objeto, não uma lista.
fn parse_volumes(output: &str) -> Vec<UsbDrive> {
    #[derive(Deserialize)]
    struct VolumeEntry {
        #[serde(rename = "DriveLetter")]
        drive_letter: Option<String>,
        #[serde(rename = "FileSystemLabel")]
        file_system_label: Option<String>,
        #[serde(rename = "SizeRemaining")]
        size_remaining: u64,
    }

    if output.trim().is_empty() {
        return Vec::new();
    }

    let volumes: Vec<VolumeEntry> = serde_json::from_str(output)
        .or_else(|_| serde_json::from_str::<VolumeEntry>(output).map(|v| vec![v]))
        .unwrap_or_else(|_| {
            output
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        });

    volumes
        .into_iter()
        .filter_map(|vol| {
            let letter = vol.drive_letter?;
            Some(UsbDrive {
                letter,
                label: vol
                    .file_system_label
                    .unwrap_or_else(|| "Sem Rótulo".to_string()),
                free_gb: vol.size_remaining as f64 / (1024.0 * 1024.0 * 1024.0),
            })
        })
        .collect()
}

/// "d", "D:", " d " -> "D". None se não for exatamente uma letra A-Z.
/// Valida antes de interpolar na linha de comando do PowerShell.
fn normalize_letter(input: &str) -> Option<String> {
    let letter = input.trim().trim_end_matches(':').to_uppercase();
    let mut chars = letter.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Some(letter),
        _ => None,
    }
}

/// Busca um drive por letra em qualquer barramento (USB, SATA, NVMe, cartão).
fn find_drive_by_letter(runner: &dyn CommandRunner, input: &str) -> Option<UsbDrive> {
    let letter = normalize_letter(input)?;
    let command = format!(
        "Get-Volume -DriveLetter '{}' | Where-Object {{ $_.DriveLetter }} | Select-Object DriveLetter, FileSystemLabel, SizeRemaining | ConvertTo-Json -Depth 3",
        letter
    );
    let mut lines = Vec::new();
    runner
        .run_captured(&command, 10, &mut |line| lines.push(line.to_string()))
        .ok()?;
    parse_volumes(&lines.join("\n")).into_iter().next()
}

/// Resolve a escolha do usuário: número da lista (1-N) ou letra digitada (ex: D:).
/// None = cancelado (0), entrada inválida ou drive inexistente.
pub fn resolve_drive(
    runner: &dyn CommandRunner,
    input: &str,
    drives: &[UsbDrive],
) -> Option<UsbDrive> {
    let input = input.trim();
    if let Ok(n) = input.parse::<usize>() {
        if n >= 1 && n <= drives.len() {
            return Some(drives[n - 1].clone());
        }
        if n == 0 {
            return None;
        }
    }
    find_drive_by_letter(runner, input)
}

fn get_user_profile_path() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn get_username() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string())
}

fn get_timestamp() -> String {
    Utc::now().format("%Y%m%d_%H%M%S").to_string()
}

fn write_backup_log(backup_root: &Path, message: &str) -> Result<(), std::io::Error> {
    let log_path = backup_root.join("backup_log.txt");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    writeln!(
        file,
        "[{}] {}",
        Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
        message
    )?;
    Ok(())
}

/// Copia um arquivo e devolve o stats local + linha de log (se houver falha
/// ou skip) para o chamador agregar fora da thread de cópia.
fn copy_file_with_verification(
    src: &Path,
    dst: &Path,
    created_dirs: &mut HashSet<PathBuf>,
) -> Result<(BackupStats, Option<String>), std::io::Error> {
    let mut stats = BackupStats::default();

    // Symlink checado antes de `metadata`, que segue o link: um symlink
    // quebrado faria o `?` abaixo propagar e abortar o backup inteiro.
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() {
        stats.failed_files = 1;
        return Ok((
            stats,
            Some(format!("IGNORADO (symlink): {}", src.display())),
        ));
    }

    // Check if destination exists and is identical (idempotency)
    if let Ok(dst_meta) = fs::metadata(dst)
        && src_meta.len() == dst_meta.len()
        && let (Ok(src_modified), Ok(dst_modified)) = (src_meta.modified(), dst_meta.modified())
        && src_modified == dst_modified
    {
        stats.skipped_unchanged = 1;
        return Ok((stats, None));
    }

    // Create parent directories if needed (cache evita syscalls por arquivo)
    if let Some(parent) = dst.parent()
        && !created_dirs.contains(parent)
    {
        fs::create_dir_all(parent)?;
        created_dirs.insert(parent.to_path_buf());
    }

    // Copy the file
    match fs::copy(src, dst) {
        Ok(bytes_copied) => {
            // Verify copy by comparing size
            if let Ok(dst_meta) = fs::metadata(dst)
                && dst_meta.len() == src_meta.len()
            {
                stats.copied_files = 1;
                stats.copied_bytes = bytes_copied;
                return Ok((stats, None));
            }
            // If verification fails, count as failed
            stats.failed_files = 1;
            Ok((stats, Some(format!("FALHA VERIFICAÇÃO: {}", src.display()))))
        }
        Err(e) => {
            stats.failed_files = 1;
            Ok((
                stats,
                Some(format!("ERRO COPIA ({}) : {}", src.display(), e)),
            ))
        }
    }
}

/// Teto de workers de cópia: esconde latência de arquivos pequenos sem
/// disputar seeks em HD USB rotativo.
const MAX_COPY_WORKERS: usize = 4;

/// Copia o conteúdo de `src_folder` para dentro de `dst_folder`.
///
/// Corpo único usado pelo backup de perfil, pelo backup portátil e pela
/// restauração — todos compartilham a verificação de tamanho, o skip de
/// symlinks, a contagem de falhas e o log em `backup_root`.
///
/// `ignored` limpa nomes de pasta/extensão de cache; vazio = copia tudo.
pub fn copy_tree_contents(
    src_folder: &Path,
    dst_folder: &Path,
    stats: &mut BackupStats,
    backup_root: &Path,
    dry_run: bool,
    ignored: &[&str],
) -> Result<(), std::io::Error> {
    if !src_folder.exists() {
        return Ok(()); // Folder doesn't exist, skip silently
    }

    if dry_run {
        // In dry-run, just count what would be copied
        for entry in walkdir::WalkDir::new(src_folder)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            let rel_path = relative_path(entry.path(), src_folder);
            if is_ignored_path(&rel_path, ignored) {
                continue;
            }
            if entry.file_type().is_file() {
                stats.copied_files += 1;
                if let Ok(meta) = fs::metadata(entry.path()) {
                    stats.copied_bytes += meta.len();
                }
            } else if entry.file_type().is_symlink() {
                // Espelha a cópia real: symlinks são ignorados e contados.
                stats.failed_files += 1;
            }
        }
        return Ok(());
    }

    // `!is_dir()` (e não `is_file()`) deixa symlinks chegarem à cópia, que os
    // conta em `failed_files` e registra o log; com `is_file()` eles eram
    // ignorados em silêncio.
    let files: Vec<(PathBuf, PathBuf)> = walkdir::WalkDir::new(src_folder)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| !entry.file_type().is_dir())
        .filter_map(|entry| {
            let rel_path = relative_path(entry.path(), src_folder);
            if is_ignored_path(&rel_path, ignored) {
                return None;
            }
            Some((entry.into_path(), dst_folder.join(rel_path)))
        })
        .collect();

    if files.is_empty() {
        return Ok(());
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, MAX_COPY_WORKERS);

    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let first_err: Mutex<Option<std::io::Error>> = Mutex::new(None);

    let results: Vec<(BackupStats, Vec<String>)> = std::thread::scope(|scope| {
        let (next, stop, first_err, files) = (&next, &stop, &first_err, &files);
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    let mut local = BackupStats::default();
                    let mut logs = Vec::new();
                    let mut created_dirs = HashSet::new();
                    while !stop.load(Ordering::Relaxed) {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((src, dst)) = files.get(i) else {
                            break;
                        };
                        match copy_file_with_verification(src, dst, &mut created_dirs) {
                            Ok((file_stats, log)) => {
                                merge_stats(&mut local, &file_stats);
                                if let Some(line) = log {
                                    logs.push(line);
                                }
                            }
                            Err(e) => {
                                if let Ok(mut slot) = first_err.lock()
                                    && slot.is_none()
                                {
                                    *slot = Some(e);
                                }
                                stop.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                    (local, logs)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("copy worker panicked"))
            .collect()
    });

    let mut merged = BackupStats::default();
    for (local, logs) in results {
        merge_stats(&mut merged, &local);
        for line in logs {
            let _ = write_backup_log(backup_root, &line);
        }
    }
    if let Some(e) = first_err.into_inner().unwrap_or(None) {
        return Err(e);
    }
    merge_stats(stats, &merged);
    Ok(())
}

fn relative_path(path: &Path, root: &Path) -> PathBuf {
    path.strip_prefix(root)
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|_| path.file_name().map(PathBuf::from).unwrap_or_default())
}

fn is_ignored_path(path: &Path, ignored: &[&str]) -> bool {
    if ignored.is_empty() {
        return false;
    }

    for component in path.components() {
        let name = component.as_os_str().to_string_lossy();
        if ignored.iter().any(|rule| rule.eq_ignore_ascii_case(&name)) {
            return true;
        }
    }

    // Extensões informadas com ponto (ex.: ".tmp").
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ignored.iter().any(|rule| {
                rule.strip_prefix('.')
                    .is_some_and(|r| r.eq_ignore_ascii_case(ext))
            })
        })
}

pub fn copy_folder_incremental(
    src_root: &Path,
    folder_name: &str,
    dst_root: &Path,
    stats: &mut BackupStats,
    backup_root: &Path,
    dry_run: bool,
) -> Result<(), std::io::Error> {
    copy_tree_contents(
        &src_root.join(folder_name),
        &dst_root.join("Perfil").join(folder_name),
        stats,
        backup_root,
        dry_run,
        &[],
    )
}

/// Normaliza uma letra de drive (`E`, `E:`, `e:\`) para o caminho raiz `E:\`.
pub fn drive_root(letter: &str) -> PathBuf {
    let letter = letter.trim().trim_end_matches([':', '\\']).to_uppercase();
    PathBuf::from(format!("{}:\\", letter))
}

/// Caminho do snapshot: `<drive>:\RustWinTool_Backup\<usuario>\<timestamp>`.
///
/// Calculado uma única vez por backup para que perfil, programas e portáteis
/// caiam na mesma pasta (serializar o timestamp aqui evita que um segundo de
/// diferença separe o snapshot em dois diretórios).
pub fn backup_root_path(drive: &UsbDrive) -> PathBuf {
    drive_root(&drive.letter)
        .join("RustWinTool_Backup")
        .join(get_username())
        .join(get_timestamp())
}

fn merge_stats(target: &mut BackupStats, other: &BackupStats) {
    target.copied_files += other.copied_files;
    target.skipped_unchanged += other.skipped_unchanged;
    target.failed_files += other.failed_files;
    target.copied_bytes += other.copied_bytes;
}

pub fn backup_user_profile(
    config: &BackupConfig,
    backup_root: &Path,
) -> Result<BackupStats, std::io::Error> {
    let mut stats = BackupStats::default();
    let user_profile = get_user_profile_path();

    // Create backup root directory
    if !config.dry_run {
        fs::create_dir_all(backup_root)?;
        let _ = write_backup_log(
            backup_root,
            &format!("Iniciando backup de perfil para {}", backup_root.display()),
        );
        let _ = write_backup_log(
            backup_root,
            &format!(
                "Configuração: dry_run={}, pastas={:?}",
                config.dry_run, config.folders
            ),
        );
    }

    // Copy each configured folder
    for folder in &config.folders {
        let _ = write_backup_log(backup_root, &format!("Processando pasta: {}", folder));
        copy_folder_incremental(
            &user_profile,
            folder,
            backup_root,
            &mut stats,
            backup_root,
            config.dry_run,
        )?;
    }

    let _ = write_backup_log(
        backup_root,
        &format!("Backup de perfil concluído: {:?}", stats),
    );
    Ok(stats)
}

/// Backup do inventário de programas: Registro (via `winreg`) + relatórios
/// reinstaláveis + exportação do winget quando disponível.
pub fn backup_installed_programs(
    runner: &dyn CommandRunner,
    config: &BackupConfig,
    backup_root: &Path,
) -> Result<BackupStats, std::io::Error> {
    let mut stats = BackupStats::default();
    let programs_dir = backup_root.join("Programas");

    if !config.dry_run {
        fs::create_dir_all(&programs_dir)?;
        let _ = write_backup_log(backup_root, "Iniciando backup de programas instalados");
    }

    // 1. Inventário do Registro (HKCU / HKLM / WOW6432Node).
    let programs = programs::collect_installed_programs();
    let (system, user) = programs::count_by_scope(&programs);
    let _ = write_backup_log(
        backup_root,
        &format!(
            "Inventário: {} programas ({} do usuário, {} do sistema)",
            programs.len(),
            user,
            system
        ),
    );

    if !config.dry_run {
        write_program_artifacts(
            &programs_dir,
            &programs,
            &config.resolved_portable_folders(),
        )?;
        stats.copied_files += 3;
        stats.copied_bytes += dir_file_size(&programs_dir);
    }

    // 2. winget export — falha aqui não é falha do backup (apenas aviso).
    if config.winget_export {
        export_winget_manifest(
            runner,
            backup_root,
            &programs_dir,
            config.dry_run,
            &mut stats,
        )?;
    } else {
        let _ = write_backup_log(backup_root, "Exportação winget desativada na configuração");
    }

    let _ = write_backup_log(
        backup_root,
        &format!("Backup de programas concluído: {:?}", stats),
    );
    Ok(stats)
}

fn dir_file_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Escreve `programas-instalados.json`, `.md` e `reinstall-programas.ps1`.
fn write_program_artifacts(
    programs_dir: &Path,
    programs: &[crate::programs::ProgramEntry],
    portable_folders: &[String],
) -> Result<(), std::io::Error> {
    programs::write_program_reports(programs_dir, programs, portable_folders)
}

fn export_winget_manifest(
    runner: &dyn CommandRunner,
    backup_root: &Path,
    programs_dir: &Path,
    dry_run: bool,
    stats: &mut BackupStats,
) -> Result<(), std::io::Error> {
    let winget_path = programs_dir.join("apps_winget.json");
    let winget_command = format!(
        r#"winget export -o "{}" --accept-source-agreements"#,
        winget_path.display()
    );

    if dry_run {
        // Não executa o winget na simulação — só verifica se ele existe.
        let available = winget_available(runner);
        let _ = write_backup_log(
            backup_root,
            &format!(
                "DRY-RUN: winget {}",
                if available {
                    "disponível (export não executado)"
                } else {
                    "não encontrado no ambiente"
                }
            ),
        );
        return Ok(());
    }

    let result = runner.run_captured(&winget_command, 120, &mut |_| {});

    match result {
        Ok(result) if result.exit_code == 0 && winget_path.exists() => {
            let _ = write_backup_log(backup_root, "winget export concluído com sucesso");
            stats.copied_files += 1;
            stats.copied_bytes += fs::metadata(&winget_path)?.len();
        }
        Ok(result) => {
            let _ = write_backup_log(
                backup_root,
                &format!(
                    "AVISO: winget export falhou (código {}); use programas-instalados.json: {}",
                    result.exit_code,
                    result.stderr.trim()
                ),
            );
        }
        Err(e) => {
            let _ = write_backup_log(
                backup_root,
                &format!(
                    "AVISO: winget não disponível ou erro: {}; use programas-instalados.json",
                    e
                ),
            );
        }
    }

    Ok(())
}

/// `winget --version` indica disponibilidade sem gerar side effects.
pub fn winget_available(runner: &dyn CommandRunner) -> bool {
    match runner.run_captured("winget --version", 30, &mut |_| {}) {
        Ok(result) => result.exit_code == 0,
        Err(_) => false,
    }
}

/// Backup físico dos aplicativos portáteis do usuário para o HD externo.
pub fn backup_portable_programs(
    drive: &UsbDrive,
    config: &BackupConfig,
    backup_root: &Path,
) -> Result<BackupStats, std::io::Error> {
    let mut stats = BackupStats::default();
    let folders = config.resolved_portable_folders();
    if folders.is_empty() {
        return Ok(stats);
    }

    let portable_root = backup_root.join("Portateis");
    if !config.dry_run {
        fs::create_dir_all(&portable_root)?;
        let _ = write_backup_log(
            backup_root,
            &format!("Iniciando backup de aplicativos portáteis: {:?}", folders),
        );
    }

    let free_bytes = (drive.free_gb * 1024.0 * 1024.0 * 1024.0) as u64;

    for folder in &folders {
        let src = PathBuf::from(folder);
        if !src.is_dir() {
            let _ = write_backup_log(
                backup_root,
                &format!("Pasta inexistente ignorada: {}", folder),
            );
            continue;
        }

        // Espaço livre: evita encher o HD com uma cópia parcial.
        let estimated = programs::estimate_portable_size(std::slice::from_ref(folder));
        if !config.dry_run && free_bytes > 0 && estimated > free_bytes {
            let _ = write_backup_log(
                backup_root,
                &format!(
                    "AVISO: {} precisa de {:.2} GB e resta apenas {:.2} GB — cópia ignorada",
                    folder,
                    estimated as f64 / (1024.0 * 1024.0 * 1024.0),
                    drive.free_gb
                ),
            );
            stats.failed_files += 1;
            continue;
        }

        let app_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Aplicativo")
            .to_string();

        copy_tree_contents(
            &src,
            &portable_root.join(&app_name),
            &mut stats,
            backup_root,
            config.dry_run,
            PORTABLE_IGNORED,
        )?;
    }

    let _ = write_backup_log(
        backup_root,
        &format!("Backup de aplicativos portáteis concluído: {:?}", stats),
    );
    Ok(stats)
}

pub fn run_full_backup(
    runner: &dyn CommandRunner,
    drive: &UsbDrive,
    config: &BackupConfig,
) -> Result<BackupStats, std::io::Error> {
    // Uma única pasta de snapshot para perfil, programas e portáteis.
    let backup_root = backup_root_path(drive);
    if !config.dry_run {
        fs::create_dir_all(&backup_root)?;
    }

    // Inventário + export do winget (rede, até 120s) roda junto com a cópia de
    // perfil/portáteis em vez de depois.
    let (profile_res, portable_res, programs_res) = std::thread::scope(|scope| {
        let programs_handle = config
            .inventory_programs
            .then(|| scope.spawn(|| backup_installed_programs(runner, config, &backup_root)));

        let profile_res = backup_user_profile(config, &backup_root);
        let portable_res = match &profile_res {
            Ok(_) => Some(backup_portable_programs(drive, config, &backup_root)),
            Err(_) => None,
        };
        let programs_res = programs_handle.map(|h| h.join().expect("programs backup panicked"));
        (profile_res, portable_res, programs_res)
    });

    let mut combined_stats = BackupStats::default();
    let profile_stats = profile_res?;
    merge_stats(&mut combined_stats, &profile_stats);

    if let Some(programs_res) = programs_res {
        let programs_stats = programs_res?;
        merge_stats(&mut combined_stats, &programs_stats);
    }

    if let Some(portable_res) = portable_res {
        let portable_stats = portable_res?;
        merge_stats(&mut combined_stats, &portable_stats);
    }

    Ok(combined_stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{CommandResult, test_utils::MockRunner};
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
    fn test_resolve_drive_list_choice_runs_no_command() {
        let runner = mock_runner_with_usb_drives();
        let drives = detect_usb_drives(&*runner).expect("Should detect drives");
        let calls_before = runner.calls.lock().unwrap().len();

        let drive = resolve_drive(&*runner, "2", &drives).expect("List choice");
        assert_eq!(drive.letter, "F");
        assert_eq!(runner.calls.lock().unwrap().len(), calls_before);
    }

    #[test]
    fn test_resolve_drive_by_typed_letter() {
        let runner = MockRunner::new();
        runner.with_result(
            "Get-Volume -DriveLetter 'D' | Where-Object { $_.DriveLetter } | Select-Object DriveLetter, FileSystemLabel, SizeRemaining | ConvertTo-Json -Depth 3",
            CommandResult {
                exit_code: 0,
                stdout: r#"{"DriveLetter":"D","FileSystemLabel":"Dados","SizeRemaining":53687091200}"#.to_string(),
                stderr: String::new(),
            },
        );

        let drive = resolve_drive(&*runner, "d:", &[]).expect("Typed letter");
        assert_eq!(drive.letter, "D");
        assert_eq!(drive.label, "Dados");
        assert!((drive.free_gb - 50.0).abs() < 0.1);
    }

    #[test]
    fn test_resolve_drive_rejects_non_letter_input() {
        let runner = MockRunner::new();
        assert!(resolve_drive(&*runner, "D' ; rm -r", &[]).is_none());
        assert!(resolve_drive(&*runner, "0", &[]).is_none());
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn test_copy_tree_parallel_counts_and_content() {
        let temp_dir = tempdir().expect("create temp dir");
        let src = temp_dir.path().join("src");
        let dst = temp_dir.path().join("dst");
        let backup_root = temp_dir.path().join("root");
        fs::create_dir_all(&backup_root).expect("create root");

        let mut total_bytes = 0u64;
        for i in 0..64 {
            let dir = src.join(format!("sub{}", i % 4));
            fs::create_dir_all(&dir).expect("create subdir");
            let content = format!("conteudo do arquivo {i}");
            total_bytes += content.len() as u64;
            fs::write(dir.join(format!("f{i}.txt")), content).expect("write file");
        }

        let mut stats = BackupStats::default();
        copy_tree_contents(&src, &dst, &mut stats, &backup_root, false, &[]).expect("copy");

        assert_eq!(stats.copied_files, 64);
        assert_eq!(stats.failed_files, 0);
        assert_eq!(stats.copied_bytes, total_bytes);
        assert_eq!(
            fs::read_to_string(dst.join("sub3").join("f63.txt")).expect("read dst"),
            "conteudo do arquivo 63"
        );

        // Recópia sem falhas: skip no Windows (preserva mtime), cópia no Linux.
        let mut stats2 = BackupStats::default();
        copy_tree_contents(&src, &dst, &mut stats2, &backup_root, false, &[]).expect("recopy");
        assert_eq!(stats2.failed_files, 0);
        assert_eq!(stats2.copied_files + stats2.skipped_unchanged, 64);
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
    fn test_expand_env_and_resolve_portable_folders() {
        unsafe {
            std::env::set_var("RWT_TEST_TOOLS", "C:\\Tools");
        }

        let config = BackupConfig {
            portable_folders: vec![
                "%RWT_TEST_TOOLS%".to_string(),
                "C:\\Tools".to_string(), // duplicata real, ignorada
                "  ".to_string(),        // vazia, ignorada
                "%VAR_INEXISTENTE_RWT%".to_string(), // fica literal
            ],
            ..Default::default()
        };

        let resolved = config.resolved_portable_folders();
        assert_eq!(resolved, vec!["C:\\Tools", "%VAR_INEXISTENTE_RWT%"]);
    }

    #[test]
    fn test_expand_env_replaces_known_variables() {
        unsafe {
            std::env::set_var("RWT_TEST_ONE", "valor");
        }
        assert_eq!(
            expand_env("antes_%RWT_TEST_ONE%_depois"),
            "antes_valor_depois"
        );
        assert_eq!(expand_env("sem variavel"), "sem variavel");
        assert_eq!(expand_env("%RWT_TEST_ONE%"), "valor");
    }

    #[test]
    fn test_portable_copy_ignores_caches() {
        let temp_dir = tempdir().expect("create temp dir");
        let src = temp_dir.path().join("Tools");
        let backup_root = temp_dir.path().join("backup_root");
        fs::create_dir_all(&src).expect("create src");
        fs::create_dir_all(&backup_root).expect("create backup root");

        // Cópia normal + lixo de cache.
        fs::create_dir_all(src.join("Cache")).expect("create cache dir");
        fs::write(src.join("app.exe"), "binario").expect("write app");
        fs::write(src.join("Cache").join("data_0"), "cache").expect("write cache");
        fs::write(src.join("transient.tmp"), "tmp").expect("write tmp");
        fs::create_dir_all(src.join("GPUCache")).expect("create gpu cache dir");
        fs::write(src.join("GPUCache").join("x"), "gpu").expect("write gpu");

        let mut stats = BackupStats::default();
        copy_tree_contents(
            &src,
            &temp_dir.path().join("Portateis").join("Tools"),
            &mut stats,
            &backup_root,
            false,
            PORTABLE_IGNORED,
        )
        .expect("copy with ignore");

        assert_eq!(stats.copied_files, 1);
        assert!(
            !temp_dir
                .path()
                .join("Portateis")
                .join("Tools")
                .join("Cache")
                .exists()
        );
        assert!(
            !temp_dir
                .path()
                .join("Portateis")
                .join("Tools")
                .join("app.exe.tmp")
                .exists()
        );
    }

    #[test]
    fn test_profile_copy_has_no_ignore_filter() {
        let temp_dir = tempdir().expect("create temp dir");
        let src = temp_dir.path().join("source");
        let backup_root = temp_dir.path().join("backup_root");
        fs::create_dir_all(&src).expect("create src");
        fs::create_dir_all(&backup_root).expect("create backup root");
        fs::create_dir_all(src.join("Cache")).expect("create cache dir");
        fs::write(src.join("Cache").join("fotos.zip"), "dados").expect("write");

        let mut stats = BackupStats::default();
        copy_tree_contents(
            &src,
            &temp_dir.path().join("dest"),
            &mut stats,
            &backup_root,
            false,
            &[],
        )
        .expect("copy without ignore");

        // Perfil continua copiando tudo (filtro vale só para portáteis).
        assert_eq!(stats.copied_files, 1);
        assert!(temp_dir.path().join("dest").join("Cache").exists());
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
}
