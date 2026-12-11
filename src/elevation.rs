#[cfg(windows)]
use windows::Win32::Foundation::{HANDLE};
#[cfg(windows)]
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
#[cfg(windows)]
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
#[cfg(windows)]
use windows::Win32::UI::Shell::ShellExecuteW;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
pub fn is_elevated() -> bool {
    unsafe {
        let mut token_handle = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token_handle).is_err() {
            return false;
        }

        let mut elevation = TOKEN_ELEVATION::default();
        let mut return_length = 0u32;
        
        let result = GetTokenInformation(
            token_handle,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_length,
        );

        let _ = windows::Win32::Foundation::CloseHandle(token_handle);
        
        result.is_ok() && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(windows)]
pub fn reexecute_elevated(args: &[String]) -> ! {
    let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("rustwintool.exe"));
    let exe_str = exe.to_string_lossy().to_string();
    
    let mut params = String::new();
    for arg in args.iter().skip(1) {
        params.push_str(arg);
        params.push(' ');
    }

    let exe_wide = to_wide(&exe_str);
    let params_wide = to_wide(&params);
    let verb_wide = to_wide("runas");

    unsafe {
        ShellExecuteW(
            None,
            windows::core::PCWSTR(verb_wide.as_ptr()),
            windows::core::PCWSTR(exe_wide.as_ptr()),
            windows::core::PCWSTR(params_wide.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
    
    std::process::exit(0);
}

#[cfg(not(windows))]
pub fn reexecute_elevated(_args: &[String]) -> ! {
    eprintln!("Elevação de privilégios não suportada nesta plataforma");
    std::process::exit(1);
}

pub fn require_elevation_or_exit(args: &[String]) {
    if !is_elevated() {
        eprintln!("Privilégios de administrador necessários. Reexecutando como administrador...");
        reexecute_elevated(args);
    }
}

pub fn run_as_admin(command: &str) -> Result<(), std::io::Error> {
    #[cfg(windows)]
    {
        let _command_wide = to_wide(command);
        let verb_wide = to_wide("runas");
        let params_wide = to_wide("/C");
        let exe_wide = to_wide("powershell.exe");

        let result = unsafe {
            ShellExecuteW(
                None,
                windows::core::PCWSTR(verb_wide.as_ptr()),
                windows::core::PCWSTR(exe_wide.as_ptr()),
                windows::core::PCWSTR(params_wide.as_ptr()),
                None,
                SW_SHOWNORMAL,
            )
        };

        if result.0 as usize <= 32 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("Falha ao executar como administrador: {:?}", result),
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("powershell.exe")
            .args(&["/C", command])
            .status()?;
        Ok(())
    }
}