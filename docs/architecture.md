# Architektur

wmux ist eine Tauri-2-App: ein Rust-Prozess mit einem WebView2-Fenster. Die Oberfläche ist
TypeScript ohne Framework, die Terminals sind xterm.js.

```
Fenster "main" (ohne Rahmen, transparent, 12 px Rundung per CSS)
├── WebView "main": Oberfläche (src/)
└── WebViews "b…": je ein eingebetteter Browser-Bereich, als Kind des Fensters
```

## Rust (`src-tauri/src`)

| Datei | Aufgabe |
| --- | --- |
| `wsl.rs` | Prüft, ob WSL2 nutzbar ist (`wsl -l -v`), wählt die Standard-Distribution (ohne docker-desktop, podman-machine, rancher-desktop) und ermittelt das Linux-Home samt UNC-Pfad. |
| `shells.rs` | Findet Git Bash (Standard-Installationsorte, sonst neben `git.exe`) und PowerShell; `shell_env` meldet der Oberfläche, was es gibt. |
| `pty.rs` | Terminals über ConPTY (`portable-pty`). Die Oberfläche wählt WSL2, sonst Git Bash, sonst PowerShell; Programmpfade bestimmt Rust selbst. WSL: `wsl.exe -d <Distro> --exec sh -c …` wechselt ins Verzeichnis (Windows-Pfade per `wslpath`) und startet `bash -l`, Variablen gehen über `WSLENV` nach Linux. bash meldet das Verzeichnis per OSC 7 (`PROMPT_COMMAND`), PowerShell per OSC 9;9. Ausgabe als Rohbytes über einen Tauri-Channel, Ende als Event `pty-exit`. |
| `accounts.rs` | Findet Claude-Accounts (`.claude`, `.claude2`, `.claude-*`) im WSL-Home und im Windows-Home und fragt deren Limits ab. In WSL bekommt ein Account sein `CLAUDE_CONFIG_DIR` als Linux-Pfad; ist er nur unter Windows angemeldet, über `/mnt/<Laufwerk>/…`. |
| `browser.rs` | Legt Browser-WebViews an, verschiebt, zeigt und schließt sie. Navigation und Titel gehen als Events zurück. |

Aufräumbefehle (`browser_close_all`, `pty_kill_all`) laufen beim Start der Oberfläche und
nehmen nur Aufrufe aus der WebView `main` an.

## Oberfläche (`src`)

| Datei | Aufgabe |
| --- | --- |
| `main.ts` | Zustand (Workspaces → Tabs → Baum aus Bereichen), Rendering, Tastenkürzel, Speichern |
| `terminal.ts` | `TermView`: xterm.js plus PTY, Titel, Benachrichtigungen (Bell, OSC 9, OSC 777), Kopieren und Einfügen; blendet Ubuntus sudo-Hinweis beim Shell-Start aus |
| `browser.ts` | `BrowserView`: Adressleiste und Platzhalter, über den das native WebView gelegt wird |
| `menu.ts` | Kontextmenü im App-Design, auch als Liste für Auswahlfelder |
| `tooltip.ts` | Tooltips im App-Design statt der nativen `title`-Tooltips |
| `usage.ts` | Limits-Karten |
| `settings.ts` | Einstellungen (Schriftgröße, Startordner, Benachrichtigungen) in localStorage |
| `update.ts` | Auto-Update: prüft beim Start und alle 6 Stunden, Hinweis unten in der Seitenleiste, installiert auf Klick |
| `icons.ts` | Lucide-Icons als SVG-Strings |
| `styles/` | Design-System, siehe `design-system.md` |

### Datenmodell

- **Workspace:** Name (eigener oder Claude-Titel), Account, angeheftet, Tabs.
- **Tab:** Baum aus Bereichen. Ein Blatt ist `TermView` oder `BrowserView`, ein Knoten
  ist eine Teilung (`row`/`col`) mit Verhältnis.
- **Gespeichert** in `localStorage`: je Workspace Name, Account, angeheftet und Verzeichnis.
  Beim Start bekommt jeder Workspace ein frisches Terminal in seinem Verzeichnis.

### Wartende Terminals

Jedes `TermView` hat ein Flag `attention`. Es wird gesetzt, wenn Claude fertig wird (der
Braille-Spinner im Fenstertitel verschwindet) oder sich per Bell, OSC 9 oder OSC 777 meldet,
außer der Nutzer schaut gerade auf genau dieses Terminal. Gelöscht wird es beim Fokussieren
oder bei einer Eingabe. Die Seitenleiste zeigt je Workspace die Zahl der Terminals mit Flag.
Ist wmux nicht im Vordergrund, kommt zusätzlich eine Windows-Benachrichtigung.

### Browser über HTML

Ein natives WebView liegt immer über dem HTML. `BrowserView.sync()` hält es deckungsgleich
mit seinem Platzhalter, blendet es aus, wenn der Bereich unsichtbar ist, ein Dialog offen ist
oder ein Menü es überdeckt, und lässt an Fensterkanten 4 px frei (runde Ecken, Griffe zum
Größenändern).

### Limits

`fetch_usage` liest den Access-Token aus `.credentials.json` und fragt
`api.anthropic.com/api/oauth/usage` ab, denselben Endpunkt wie `/usage` in Claude Code.
wmux erneuert den Token nie selbst, damit es Claude Code nicht den Refresh-Token wegrotiert.

## Updates und Releases

Ein Tag `v<version>` startet `.github/workflows/release.yml`: Version prüfen, Typprüfung,
Clippy, Tests, Bauen mit `tauri-action`, Installer und `latest.json` mit dem privaten
Schlüssel aus der Umgebung `release` signieren, als Entwurf hochladen, Smoke-Test (die App
muss 20 s laufen), dann veröffentlichen. Die App fragt
`releases/latest/download/latest.json` ab und prüft die Signatur gegen den öffentlichen
Schlüssel in `tauri.conf.json`. Zurückrollen: den Release löschen oder wieder zum Entwurf
machen, dann gilt der vorherige als `latest`.

## Rechte

`src-tauri/capabilities/default.json` gilt nur für die WebView `main`. Seiten in
Browser-Bereichen haben keinen Zugriff auf Tauri-Befehle.
