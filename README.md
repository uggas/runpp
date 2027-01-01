# Run++

A fast, lightweight Windows quick-launcher written in Rust. Native port of [runpp-dotnet](https://github.com).

![Run++ Command Launcher](assets/prompt-command.png)

## Features

- **Command Launcher:** Instant fuzzy/substring search across custom commands, Start Menu shortcuts, `PATH` executables, Registry App Paths, Control Panel applets (`.cpl`), and recent documents.
- **Fast Local File Search:** Dedicated file search mode (`f ` prefix or `Ctrl+F`) with wildcard globbing (`*`, `?`), extension filters (`ext:pdf`, `*.rs`), and `folder:` / `file:` prefixes.
- **Custom Commands & Arguments:** Define aliases with `{*}` or `{0}` argument substitution, per-command global hotkeys, and legacy `CustomCommands.xsd` XML import/export.
- **Adaptive Ranking:** Learns from your query history and usage frequency to surface top matches first.
- **System Tray & Auto-Update:** Lives quietly in the tray, supports starting with Windows, and checks GitHub Releases for one-click updates.

## Screenshots

| File Search Mode | Context Menu |
| :---: | :---: |
| ![File Search Mode](assets/prompt-files.png) | ![Context Menu](assets/runpp-context-menu.png) |

| New Command Editor | Custom Commands (Import / Export) |
| :---: | :---: |
| ![New Command Editor](assets/runpp-new-command.png) | ![Custom Commands](assets/runpp-import-export-commands.png) |

| Options — General | Options — File Search |
| :---: | :---: |
| ![Options General](assets/runpp-options-general.png) | ![Options File Search](assets/runpp-options-filesearch.png) |

| Options — Appearance | |
| :---: | :---: |
| ![Options Appearance](assets/runpp-options-appearance.png) | |

## Installation

1. Download `runpp-windows-x86_64.exe` (or `.zip`) from the [Releases](https://github.com) page.
2. Place `runpp.exe` in a permanent folder (for example, `C:\Tools\Runpp\`) so self-updates and startup registration work cleanly.
3. Run `runpp.exe`.

## Default Hotkeys & Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt + Space` | Show / focus Run++ prompt |
| `Alt + Shift + X` | Exit Run++ |
| `Ctrl + F` or `f ` | Switch to File Search mode |
| `Esc` | Return to Command mode or hide prompt |
| `Enter` | Launch selected command or open file |
| `Ctrl + Enter` | Reveal selected file in File Explorer |

## Building from Source

Requires the [Rust toolchain](https://rustup.rs) (Edition 2024) on Windows:

```powershell
git clone https://github.com
cd runpp
cargo build --release
```

The compiled binary will be at `target\release\runpp.exe`.

## Configuration & Data

Settings, custom commands, query history, and the binary file index cache are stored in `%APPDATA%\runpp\` (`commands.json`, `settings.json`, `query_history.json`, `file_index.bin`).

## License

[MIT](LICENSE)
