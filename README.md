# wmux

Terminal-Multiplexer für Claude Code unter Windows, nach dem Vorbild von cmux auf macOS.
Tauri 2 (Rust) mit ConPTY und xterm.js.

- **Workspaces** in der Seitenleiste, jeder mit Tabs und geteilten Bereichen
- **Claude-Limits** (5 h / 7 Tage) für jeden Account: `~/.claude` = Claude 1, `~/.claude2` = Claude 2, `~/.claude-xyz` = Claude xyz
- Ein Workspace gehört zu einem Account: seine Shells bekommen das passende `CLAUDE_CONFIG_DIR`
- Titel des Workspaces kommt von Claude Code (✳-Titel), der Pfad per OSC 9;9 aus PowerShell
- Benachrichtigungen (Bell, OSC 9, OSC 777) markieren den Workspace und zeigen einen Windows-Toast, wenn wmux nicht im Vordergrund ist
- Workspaces (Name, Ordner, Account) bleiben über Neustarts erhalten

## Entwickeln

```powershell
pnpm install
pnpm tauri dev
```

## Installer bauen

```powershell
pnpm tauri build   # src-tauri/target/release/bundle/nsis/wmux_*_x64-setup.exe
```

## Tastenkürzel

| Kürzel | Aktion |
| --- | --- |
| Strg+Umschalt+N | Neuer Workspace |
| Strg+Umschalt+O | Workspace aus Ordner |
| Strg+Umschalt+T | Neuer Tab |
| Strg+Umschalt+D / E | Rechts / unten teilen |
| Strg+Umschalt+W | Bereich, Tab oder Workspace schließen |
| Strg+Tab | Nächster Tab |
| Strg+1 … 9 | Workspace wechseln |
| Strg+Umschalt+↑ / ↓ | Vorheriger / nächster Workspace |
| Strg+Umschalt+R | Workspace umbenennen (auch Doppelklick) |
| Strg+Umschalt+B | Seitenleiste ein/aus |
| Strg+Umschalt+C / V, Rechtsklick | Kopieren / Einfügen |
| Umschalt+Enter | Neue Zeile in Claude Code |

## Limits

wmux liest den Access-Token aus `.credentials.json` des Accounts und fragt
`api.anthropic.com/api/oauth/usage` ab (derselbe Endpunkt wie `/usage` in Claude Code).
Den Token erneuert wmux nie selbst. Ist er abgelaufen, reicht es, `claude` in diesem
Account kurz zu starten.
