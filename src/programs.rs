//! Inventário de programas instalados (Registro do Windows) e geração de
//! relatórios reinstaláveis (`programas-instalados.json`/`.md`/`.ps1`).
//!
//! O acesso ao Registro fica isolado em funções `#[cfg(windows)]`; a
//! normalização, deduplicação e geração de relatórios é pura e testável em
//! qualquer host.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Escopo de instalação do programa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgramScope {
    /// Instalado para todos os usuários (HKLM).
    System,
    /// Instalado apenas para o usuário corrente (HKCU).
    #[default]
    User,
}

impl ProgramScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProgramScope::System => "Sistema",
            ProgramScope::User => "Usuario",
        }
    }
}

/// Entrada normalizada de um programa instalado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall_string: Option<String>,
    pub scope: ProgramScope,
}

/// Entrada crua lida de uma chave do Registro (valores como strings).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawProgramEntry {
    pub name: Option<String>,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_string: Option<String>,
    pub scope: ProgramScope,
    /// `SystemComponent = 1` marca pacotes internos/atualizações do sistema.
    pub system_component: bool,
    /// `ParentKeyName` presente marca uma entrada filha de outro instalador.
    pub has_parent_key: bool,
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// True para entradas que devem ser descartadas (atualizações, hotfixes e
/// componentes internos sem nome válido).
pub fn is_ignorable(raw: &RawProgramEntry) -> bool {
    if raw.system_component || raw.has_parent_key {
        return true;
    }

    let Some(name) = clean(raw.name.clone()) else {
        return true;
    };

    // Atualizações/KBs do Windows não são reinstaláveis como programas.
    let lowered = name.to_lowercase();
    lowered.starts_with("update for")
        || lowered.starts_with("hotfix")
        || lowered.starts_with("security update")
        || lowered.starts_with("kb")
        || name.starts_with("KB")
}

/// Normaliza uma entrada crua; `None` quando ela deve ser ignorada.
pub fn normalize(raw: &RawProgramEntry) -> Option<ProgramEntry> {
    if is_ignorable(raw) {
        return None;
    }

    Some(ProgramEntry {
        name: clean(raw.name.clone())?,
        version: clean(raw.version.clone()),
        publisher: clean(raw.publisher.clone()),
        install_date: clean(raw.install_date.clone()),
        install_location: clean(raw.install_location.clone()),
        uninstall_string: clean(raw.uninstall_string.clone()),
        scope: raw.scope,
    })
}

/// Normaliza uma lista de entradas cruas removendo duplicatas.
///
/// A chave de deduplicação é (nome, versão, publisher) em minúsculas; quando o
/// mesmo programa aparece em HKCU e HKLM, a entrada de escopo `System` vence.
pub fn normalize_and_dedup(raw: &[RawProgramEntry]) -> Vec<ProgramEntry> {
    let mut by_key: BTreeMap<(String, String, String), ProgramEntry> = BTreeMap::new();

    for entry in raw {
        let Some(program) = normalize(entry) else {
            continue;
        };
        let key = (
            program.name.to_lowercase(),
            program.version.clone().unwrap_or_default().to_lowercase(),
            program.publisher.clone().unwrap_or_default().to_lowercase(),
        );

        match by_key.get(&key) {
            Some(existing) if existing.scope == ProgramScope::System => {}
            Some(existing) if existing == &program => {}
            _ => {
                by_key.insert(key, program);
            }
        }
    }

    let mut programs: Vec<ProgramEntry> = by_key.into_values().collect();
    programs.sort_by_key(|a| a.name.to_lowercase());
    programs
}

/// Conta programas por escopo.
pub fn count_by_scope(programs: &[ProgramEntry]) -> (usize, usize) {
    let system = programs
        .iter()
        .filter(|p| p.scope == ProgramScope::System)
        .count();
    (system, programs.len() - system)
}

// ─── Acesso ao Registro (Windows) ───────────────────────────────────────────

#[cfg(windows)]
fn read_scope(hive: &winreg::RegKey, scope: ProgramScope) -> Vec<RawProgramEntry> {
    use winreg::enums::*;

    let path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let Ok(key) = hive.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for subkey_name in key.enum_keys().flatten() {
        let Ok(subkey) = key.open_subkey_with_flags(&subkey_name, KEY_READ) else {
            continue;
        };

        let get_str = |value: &str| -> Option<String> {
            subkey
                .get_value::<String, _>(value)
                .ok()
                .filter(|v| !v.trim().is_empty())
        };

        let raw = RawProgramEntry {
            name: get_str("DisplayName"),
            version: get_str("DisplayVersion"),
            publisher: get_str("Publisher"),
            // InstallDate costuma vir como aaaammdd (ou vazio); mantido cru.
            install_date: get_str("InstallDate"),
            install_location: get_str("InstallLocation"),
            uninstall_string: get_str("UninstallString"),
            scope,
            system_component: subkey.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1,
            has_parent_key: subkey.get_value::<String, _>("ParentKeyName").is_ok(),
        };

        if is_ignorable(&raw) {
            continue;
        }
        entries.push(raw);
    }

    entries
}

/// Lê o inventário de programas instalados direto do Registro do Windows.
#[cfg(windows)]
pub fn collect_installed_programs() -> Vec<ProgramEntry> {
    use winreg::enums::*;

    let mut raw = Vec::new();

    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    raw.extend(read_scope(&hkcu, ProgramScope::User));

    let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);

    raw.extend(read_scope(&hklm, ProgramScope::System));

    // WOW6432Node = programas 32 bits em Windows 64 bits.
    let path = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    if let Ok(key) = hklm.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
        for entry in read_scope(&key, ProgramScope::System) {
            raw.push(entry);
        }
    }

    normalize_and_dedup(&raw)
}

#[cfg(not(windows))]
pub fn collect_installed_programs() -> Vec<ProgramEntry> {
    Vec::new()
}

// ─── Geração dos relatórios ─────────────────────────────────────────────────

/// Pastas de aplicativos portáteis incluídas no snapshot (usadas no relatório).
pub fn portable_folders_for_report(config_folders: &[String]) -> Vec<String> {
    config_folders
        .iter()
        .filter(|f| !f.trim().is_empty())
        .cloned()
        .collect()
}

/// Escreve `programas-instalados.json` dentro de `dir`.
pub fn write_programs_json(dir: &Path, programs: &[ProgramEntry]) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("programas-instalados.json");
    let json = serde_json::to_string_pretty(programs)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, json)
}

/// Escreve `programas-instalados.md` dentro de `dir`.
pub fn write_programs_md(
    dir: &Path,
    programs: &[ProgramEntry],
    portable: &[String],
) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("programas-instalados.md");

    let (system, user) = split_by_scope(programs);
    let mut md = String::new();
    md.push_str("# Programas instalados\n\n");
    md.push_str(&format!(
        "- Total: {} ({} do usuário, {} do sistema)\n",
        programs.len(),
        user.len(),
        system.len()
    ));
    md.push_str(&format!(
        "- Gerado em: {}\n",
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
    ));

    md.push_str("\n## Programas do usuário\n\n");
    if user.is_empty() {
        md.push_str("_Nenhum programa exclusivo do usuário encontrado._\n");
    } else {
        for p in &user {
            md.push_str(&format!("- {}\n", format_program(p)));
        }
    }

    md.push_str("\n## Programas globais (sistema)\n\n");
    if system.is_empty() {
        md.push_str("_Nenhum programa global encontrado._\n");
    } else {
        for p in &system {
            md.push_str(&format!("- {}\n", format_program(p)));
        }
    }

    md.push_str("\n## Aplicativos portáteis copiados\n\n");
    let portable = portable_folders_for_report(portable);
    if portable.is_empty() {
        md.push_str("_Nenhuma pasta portátil selecionada._\n");
    } else {
        for folder in &portable {
            md.push_str(&format!("- `{}`\n", folder));
        }
    }

    std::fs::write(path, md)
}

fn format_program(p: &ProgramEntry) -> String {
    let mut parts = vec![p.name.clone()];
    if let Some(v) = &p.version {
        parts.push(format!("v{}", v));
    }
    if let Some(pub_) = &p.publisher {
        parts.push(format!("({})", pub_));
    }
    parts.join(" ")
}

fn split_by_scope(programs: &[ProgramEntry]) -> (Vec<&ProgramEntry>, Vec<&ProgramEntry>) {
    (
        programs
            .iter()
            .filter(|p| p.scope == ProgramScope::System)
            .collect(),
        programs
            .iter()
            .filter(|p| p.scope == ProgramScope::User)
            .collect(),
    )
}

/// Escreve `reinstall-programas.ps1` dentro de `dir`.
pub fn write_reinstall_script(dir: &Path, programs: &[ProgramEntry]) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("reinstall-programas.ps1");

    let mut ps = String::new();
    ps.push_str("# Script auxiliar de reinstalação gerado pelo RustWinTool.\n");
    ps.push_str("# Uso manual após formatação: revise cada linha e execute no PowerShell.\n");
    ps.push_str("# As ids do winget são estimativas — confirme com `winget search <nome>`.\n\n");
    ps.push_str("$ErrorActionPreference = 'Continue'\n\n");
    ps.push_str("# Verifica se o winget está disponível antes de começar.\n");
    ps.push_str("if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {\n");
    ps.push_str("    Write-Warning \"winget não encontrado; instale-o pela Microsoft Store ou use as linhas manuais abaixo.\"\n");
    ps.push_str("}\n\n");
    ps.push_str("# --- Programas para reinstalar ---\n");

    if programs.is_empty() {
        ps.push_str("# (nenhum programa catalogado no snapshot)\n");
    }
    for p in programs {
        let comment = format!(
            "# {}{}{}",
            p.name,
            p.version
                .as_ref()
                .map(|v| format!(" {}", v))
                .unwrap_or_default(),
            p.publisher
                .as_ref()
                .map(|pub_| format!(" — {}", pub_))
                .unwrap_or_default()
        );
        ps.push_str(&comment);
        ps.push('\n');
        ps.push_str(&format!(
            "# winget install --id \"{}\" --exact --accept-source-agreements --accept-package-agreements\n",
            winget_id(p)
        ));
        if let Some(location) = &p.install_location {
            ps.push_str(&format!(
                "# Instalador original (se ainda existir): {}\n",
                location
            ));
        }
        ps.push('\n');
    }

    std::fs::write(path, ps)
}

/// Id estimada do pacote winget a partir do nome de exibição; usada apenas como
/// dica comentada, pois a id real varia por fonte.
fn winget_id(p: &ProgramEntry) -> String {
    slug(&p.name)
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.ends_with('.') {
            out.push('.');
        }
    }
    out.trim_matches('.').to_string()
}

/// Gera os três artefatos de inventário em `dir`.
pub fn write_program_reports(
    dir: &Path,
    programs: &[ProgramEntry],
    portable_folders: &[String],
) -> Result<(), std::io::Error> {
    write_programs_json(dir, programs)?;
    write_programs_md(dir, programs, portable_folders)?;
    write_reinstall_script(dir, programs)?;
    Ok(())
}

/// Soma o tamanho (bytes) dos arquivos de cada pasta portátil existente.
pub fn estimate_portable_size(folders: &[String]) -> u64 {
    folders
        .iter()
        .map(|folder| dir_size(Path::new(folder)))
        .sum()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn user(name: &str) -> RawProgramEntry {
        RawProgramEntry {
            name: Some(name.to_string()),
            scope: ProgramScope::User,
            ..Default::default()
        }
    }

    fn system(name: &str) -> RawProgramEntry {
        RawProgramEntry {
            name: Some(name.to_string()),
            scope: ProgramScope::System,
            ..Default::default()
        }
    }

    #[test]
    fn test_normalize_ignores_system_components() {
        let raw = RawProgramEntry {
            name: Some("Microsoft Visual C++ 2019".to_string()),
            system_component: true,
            scope: ProgramScope::System,
            ..Default::default()
        };
        assert!(is_ignorable(&raw));
        assert!(normalize(&raw).is_none());
    }

    #[test]
    fn test_normalize_ignores_updates_and_unnamed() {
        assert!(is_ignorable(&user("KB5034441")));
        assert!(is_ignorable(&user("Hotfix for Windows")));
        assert!(is_ignorable(&user("Security Update for Win")));
        assert!(is_ignorable(&RawProgramEntry {
            name: Some("   ".to_string()),
            ..Default::default()
        }));
        assert!(is_ignorable(&RawProgramEntry {
            name: None,
            ..Default::default()
        }));
    }

    #[test]
    fn test_normalize_ignores_parent_key_entries() {
        let raw = RawProgramEntry {
            name: Some("Componente filho".to_string()),
            has_parent_key: true,
            ..Default::default()
        };
        assert!(is_ignorable(&raw));
    }

    #[test]
    fn test_normalize_trims_and_copies_fields() {
        let raw = RawProgramEntry {
            name: Some("  Firefox  ".to_string()),
            version: Some(" 121.0 ".to_string()),
            publisher: Some(" Mozilla ".to_string()),
            install_location: Some(" C:\\Program Files\\Firefox ".to_string()),
            uninstall_string: Some("\"C:\\uninst.exe\" /S".to_string()),
            install_date: Some("20240101".to_string()),
            scope: ProgramScope::User,
            ..Default::default()
        };

        let program = normalize(&raw).expect("entry válida");
        assert_eq!(program.name, "Firefox");
        assert_eq!(program.version.as_deref(), Some("121.0"));
        assert_eq!(program.publisher.as_deref(), Some("Mozilla"));
        assert_eq!(
            program.install_location.as_deref(),
            Some("C:\\Program Files\\Firefox")
        );
        assert_eq!(
            program.uninstall_string.as_deref(),
            Some("\"C:\\uninst.exe\" /S")
        );
        assert_eq!(program.install_date.as_deref(), Some("20240101"));
        assert_eq!(program.scope, ProgramScope::User);
    }

    #[test]
    fn test_dedup_prefers_system_scope() {
        let mut user_entry = user("7-Zip");
        user_entry.version = Some("23.01".to_string());
        let mut system_entry = system("7-Zip");
        system_entry.version = Some("23.01".to_string());
        let mut legacy = user("7-Zip");
        legacy.version = Some("23.01".to_string());

        // Ordem invertida de propósito: a última inserção não pode sobrescrever System.
        let programs = normalize_and_dedup(&[user_entry, legacy, system_entry]);

        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].scope, ProgramScope::System);
    }

    #[test]
    fn test_dedup_case_insensitive() {
        let mut a = user("FireFox");
        a.version = Some("1.0".to_string());
        let mut b = user("firefox");
        b.version = Some("1.0".to_string());

        let programs = normalize_and_dedup(&[a, b]);
        assert_eq!(programs.len(), 1);
    }

    #[test]
    fn test_count_by_scope() {
        let mut programs = normalize_and_dedup(&[user("App do usuário"), system("App global")]);
        programs.sort_by(|a, b| a.name.cmp(&b.name));

        assert_eq!(count_by_scope(&programs), (1, 1));
        assert_eq!(programs[0].name, "App do usuário");
        assert_eq!(programs[1].name, "App global");
    }

    #[test]
    fn test_reports_are_written_and_valid() {
        let temp = tempfile::tempdir().expect("temp dir");
        let programs = normalize_and_dedup(&[user("Firefox"), system("7-Zip")]);

        write_program_reports(temp.path(), &programs, &["C:\\Tools".to_string()])
            .expect("write reports");

        let json = std::fs::read_to_string(temp.path().join("programas-instalados.json"))
            .expect("json existe");
        let parsed: Vec<ProgramEntry> = serde_json::from_str(&json).expect("json parseável");
        assert_eq!(parsed.len(), 2);

        let md = std::fs::read_to_string(temp.path().join("programas-instalados.md"))
            .expect("md existe");
        assert!(md.contains("## Programas do usuário"));
        assert!(md.contains("## Programas globais (sistema)"));
        assert!(md.contains("## Aplicativos portáteis copiados"));
        assert!(md.contains("C:\\Tools"));

        let ps1 = std::fs::read_to_string(temp.path().join("reinstall-programas.ps1"))
            .expect("ps1 existe");
        assert!(ps1.contains("winget install --id"));
        assert!(ps1.contains("# Firefox"));
    }

    #[test]
    fn test_estimate_portable_size_ignores_missing_dirs() {
        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(temp.path().join("app")).expect("create app");
        std::fs::write(temp.path().join("app").join("a.bin"), vec![0u8; 10]).expect("write");

        let size = estimate_portable_size(&[
            temp.path().join("app").to_string_lossy().to_string(),
            "C:\\caminho\\inexistente".to_string(),
        ]);

        assert_eq!(size, 10);
    }
}
