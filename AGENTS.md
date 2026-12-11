# RustWinTool — Agent Guide

Windows diagnostic and repair tool written in Rust. Runs PowerShell checks, applies fixes.

## Commands

| Task | Command |
|------|---------|
| Build (debug) | `cargo build` |
| Build (release) | `cargo build --release` |
| Run interactive UI | `cargo run` |
| Run diagnostics (CLI) | `cargo run -- --diagnose` |
| Dry-run repairs | `cargo run -- --diagnose --dry-run` |
| Run all tests | `cargo test` |
| Run single test | `cargo test test_name` |
| Check formatting | `cargo fmt --check` |
| Lint | `cargo clippy` |

## CLI Modes

- **Interactive** (no args): Traditional menu UI (`src/ui.rs`)
- **Diagnostic** (`--diagnose`): Runs all checks, optionally applies repairs
  - `--dry-run` — show plan only
  - `--json` — JSON output
  - `--export <file>` — save JSON
  - `--category <cat>` — filter: eventlog, disk, services, drivers, integrity, network
  - `--severity <sev>` — filter: info, warning, critical
  - `--no-confirm` — skip prompts
  - `--list-categories` / `--list-checks` / `--list-repairs` — enumerate

## Architecture

```
src/
├── main.rs          # CLI parsing, entry point
├── lib.rs           # Module exports
├── engine.rs        # DiagnosticEngine: runs checks, filters repairs, executes
├── diagnostics/
│   ├── mod.rs       # Finding, Severity, SymptomCategory, Check trait
│   └── checks.rs    # 6 built-in checks (EventLog, Disk, Services, Drivers, Integrity, Network)
├── repairs/
│   ├── mod.rs       # Repair trait, RiskLevel, RepairStatus, RepairOutcome
│   └── implementations.rs  # 5 built-in repairs
├── services.rs      # CommandExecutor/CommandRunner traits, RealExecutor, MockRunner
├── shell.rs         # Static SHELL map for interactive UI commands
├── elevation.rs     # Admin elevation check (UAC)
└── logging.rs       # Structured logging (JSON lines)
```

### Key Types

- **Check** — `run(&dyn CommandRunner) -> Result<Vec<Finding>>`
- **Repair** — `applies_to(&[Finding]) -> bool`, `dry_run_plan()`, `execute(&dyn CommandExecutor)`
- **Finding** — `code`, `category`, `severity`, `message`, `timestamp`, `source`
- **CommandRunner** — extends `CommandExecutor` with `run_captured()` for diagnostics
- **CommandExecutor** — `execute(&str)` for repairs

### Built-in Checks (6)

1. `event_log` — System/Application events (Level ≤ 2, last 7 days)
2. `disk_health` — SMART, reliability counters, dirty bit
3. `stopped_services` — Auto-start services not running (wuauserv, bits, cryptsvc, Dnscache, Dhcp, EventLog)
4. `driver_errors` — PnP devices with Error status
5. `system_integrity` — DISM checkhealth + SFC verifyonly
6. `network_health` — Adapter status, DNS resolution, TCP connectivity (8.8.8.8:53), Winsock

### Built-in Repairs (5)

| ID | Risk | Admin | Restore Point | Triggers |
|----|------|-------|---------------|----------|
| `start_stopped_services` | Low | Yes | No | `service:stopped:*` |
| `reenumerate_pnp` | Low | Yes | No | `driver:error:*` |
| `system_integrity` | Medium | Yes | **Yes** | `dism:repairable`, `sfc:corruption_detected` |
| `network_escalated` | Medium | Yes | **Yes** | `network:dns_failure`, `network:socket_failure`, `network:connectivity_failure`, `network:adapter_down:*` |
| `disk_chkdsk_scan` | Low | Yes | No | `disk:dirty_bit:*` (not `disk:unhealthy:*`) |

## Testing

- Tests in `tests/` use `MockRunner` / `MockExecutor` from `services::test_utils`
- `mock_runner_with_no_output()` in `engine_tests.rs` sets up healthy baseline for all checks
- Run focused: `cargo test test_engine_runs_all_diagnostics`
- Tests are unit-level; no integration tests against real Windows

## Windows-Specific

- Requires **admin elevation** for repairs (enforced in `main.rs` via `elevation::require_elevation_or_exit`)
- All commands run via `powershell.exe`
- PowerShell output parsed as JSON where possible; fallback to line parsing
- Locale-dependent strings handled with case-insensitive regex (PT-BR/EN)
- Release binary at `target/release/rustwintool.exe`

## Common Pitfalls

- **Admin required** — repairs fail silently without elevation; CLI auto-relaunches elevated
- **Mock setup** — every diagnostic command in a test needs a `with_result()` or it returns empty
- **Finding codes** — must match exactly (`service:stopped:wuauserv`, `dism:repairable`, etc.)
- **Risk levels** — Medium/High repairs create restore point via `Checkpoint-Computer`
- **Idempotency** — repairs should be safe to re-run; tests verify no errors on second run

## Development Flow

1. `cargo test` — verify all pass
2. `cargo clippy` — lint
3. `cargo fmt` — format
4. Add check: implement `Check` in `checks.rs`, register in `all_checks()`
5. Add repair: implement `Repair` in `implementations.rs`, register in `all_repairs()`
6. Add test in `tests/engine_tests.rs` using `MockRunner`

## Distribution

`run.ps1` downloads latest release from GitHub and executes. Release workflow not in repo (manual `cargo build --release`).