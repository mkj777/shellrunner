# wmux

Ein Fenster für viele Claude-Code-Sitzungen unter Windows: Workspaces in der Seitenleiste, Terminals und Browser nebeneinander, die Limits aller Claude-Accounts immer im Blick.

![wmux](docs/screenshot.png)

## Features

- Workspaces in der Seitenleiste, benannt nach der Claude-Sitzung, mit Ordner, Anheften und Rechtsklick-Menü
- Tabs und geteilte Bereiche mit Terminals (bash in WSL2) und eingebettetem Browser; Links aus dem Terminal öffnen direkt daneben
- 5-Stunden- und 7-Tage-Limits für mehrere Claude-Accounts (`~/.claude`, `~/.claude2`, …), jeder Workspace arbeitet mit seinem Account
- Sieht, wenn Claude fertig ist oder eine Antwort braucht: rote Zahl am Workspace und Windows-Benachrichtigung
- Workspaces bleiben über Neustarts erhalten

## Installation

Installer unter [Releases](../../releases) herunterladen und ausführen.

Voraussetzungen:

- Windows 10 (Build 19041 oder neuer) oder Windows 11 mit WebView2 (bei Windows 11 schon dabei)
- Empfohlen: WSL2 mit einer Linux-Distribution, z. B. Ubuntu (`wsl --install` in einer PowerShell als Administrator). Fehlt es, zeigt wmux beim Start, was zu tun ist, und nimmt bis dahin Git Bash oder PowerShell.
- [Claude Code](https://claude.com/claude-code) in WSL installiert und angemeldet; für die Limits je Account

## Entwicklung

Voraussetzungen: Rust 1.98 (stable), Node.js 24, pnpm 11, Visual Studio Build Tools mit „Desktopentwicklung mit C++“.

```powershell
pnpm install
pnpm tauri dev
```

Prüfen:

```powershell
pnpm typecheck
cd src-tauri; cargo clippy --all-targets -- -D warnings; cargo test
```

## Build

```powershell
pnpm tauri build
```

Der Installer liegt danach unter `src-tauri\target\release\bundle\nsis\wmux_<version>_x64-setup.exe`, ein MSI unter `bundle\msi\`. Für die Update-Signatur müssen `TAURI_SIGNING_PRIVATE_KEY` und `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` gesetzt sein.

Release: Version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` und `package.json` erhöhen, committen, dann

```powershell
git tag v0.2.0
git push origin v0.2.0
```

Die Pipeline prüft, baut, signiert und veröffentlicht den Release. Installierte Apps bieten das Update danach selbst an.

## Danke

Vorbild ist cmux für macOS. Icons von [Lucide](https://lucide.dev), Terminal von [xterm.js](https://xtermjs.org), gebaut mit [Tauri](https://tauri.app).
