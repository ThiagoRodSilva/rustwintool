pub const SHELL: &[(&str, &str)] = &[
    (
        "Winget (Atualizar programas instalados)",
        "winget upgrade --all",
    ),
    ("sfc", "sfc /scannow"),
    ("chkdsk", "chkdsk C: /f /r"),
    (
        "DISM Reparar o Windows",
        "dism /online /cleanup-image /restorehealth",
    ),
    (
        "DISM Remover componentes antigos",
        "dism /online /cleanup-image /startcomponentcleanup",
    ),
    (
        "Repair-WindowsImage",
        "Repair-WindowsImage -Online -RestoreHealth",
    ),
    (
        "Redefinir o catálogo do Winsock (Wifi)",
        "netsh winsock reset",
    ),
    (
        "Redefinir a pilha do protocolo TCP/IP",
        "netsh int ip reset",
    ),
    ("Limpar DNS", "ipconfig /flushdns"),
];
