# Entscheidungen

- 2026-12-06 Tauri 2 mit Rust und TypeScript ohne Framework; Terminals mit xterm.js über ConPTY (portable-pty).
- 2026-12-06 Fenster ohne Windows-Rahmen, transparent, 12 px Rundung per CSS wie macOS; Fenstersteuerung im Windows-Stil rechts oben.
- 2026-12-06 Limits über den OAuth-Usage-Endpunkt von Claude Code; wmux liest den Token nur und erneuert ihn nie.
- 2026-12-06 Ein Workspace gehört zu einem Account; seine Shells bekommen das passende CLAUDE_CONFIG_DIR.
- 2026-12-06 Browser-Bereiche als native Kind-WebViews statt iframe, weil viele Seiten das Einbetten per iframe verbieten.
- 2026-12-06 Klick auf Link öffnet in wmux, Strg+Klick im Standardbrowser.
- 2026-12-06 Geteilte Bereiche ohne Abstand und Rundung, nur eine 1-px-Linie dazwischen.
- 2026-12-06 Nur Lucide-Icons, keine selbst gezeichneten.
- 2026-12-06 Kontextmenüs als eigene HTML-Komponente im App-Design statt nativer Windows-Menüs; überdeckte Browser werden solange ausgeblendet.
- 2026-12-06 Design-System aus Tokens (styles/tokens.css) und Bausteinen (styles/components.css); im Layout keine festen Farben.
- 2026-12-06 Tauri-Rechte nur für die WebView main, nicht für Browser-Bereiche.
- 2026-12-06 Beim Neuladen der Oberfläche werden alte Shells und Browser beendet statt wieder angehängt.
- 2026-12-06 Commit-Messages im Conventional-Commits-Format.
- 2026-12-06 Seitenleiste oben nur noch: Seitenleiste ein/aus, Neuer Workspace, Einstellungen rechts. Glocke, Zurück/Vor, Hilfe und Aktualisieren entfernt; Tastenkürzel stehen in den Einstellungen.
- 2026-12-06 Wartende Terminals werden pro Terminal gezählt (fertig = Spinner im Titel hört auf, Antwort nötig = Bell/OSC 9/OSC 777) und als rote Zahl am Workspace gezeigt; gelöscht beim Fokussieren oder Tippen.
- 2026-12-06 Einstellungen (Schriftgröße, Shell, Benachrichtigungen) in localStorage.
- 2026-12-06 Limits zwischengespeichert; nach 429 zehn Minuten keine Abfrage.
- 2026-12-06 Terminals laufen in WSL2 mit bash, weil Agenten dort am zuverlässigsten arbeiten. Fehlt WSL2, zeigt wmux einen Hinweis mit Befehl (dauerhaft ignorierbar) und nimmt Git Bash, ohne Git Bash PowerShell. Auswahl der Shell in den Einstellungen entfernt.
