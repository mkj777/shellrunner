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
| `pty.rs` | Shells über ConPTY (`portable-pty`). Ausgabe als Rohbytes über einen Tauri-Channel, Ende als Event `pty-exit`. PowerShell bekommt einen Prompt-Hook, der das Verzeichnis per OSC 9;9 meldet. |
| `accounts.rs` | Findet Claude-Accounts (`~/.claude`, `~/.claude2`, `~/.claude-*`) und fragt deren Limits ab. |
| `browser.rs` | Legt Browser-WebViews an, verschiebt, zeigt und schließt sie. Navigation und Titel gehen als Events zurück. |

Aufräumbefehle (`browser_close_all`, `pty_kill_all`) laufen beim Start der Oberfläche und
nehmen nur Aufrufe aus der WebView `main` an.

## Oberfläche (`src`)

| Datei | Aufgabe |
| --- | --- |
| `main.ts` | Zustand (Workspaces → Tabs → Baum aus Bereichen), Rendering, Tastenkürzel, Speichern |
| `terminal.ts` | `TermView`: xterm.js plus PTY, Titel, Benachrichtigungen (Bell, OSC 9, OSC 777), Kopieren und Einfügen |
| `browser.ts` | `BrowserView`: Adressleiste und Platzhalter, über den das native WebView gelegt wird |
| `menu.ts` | Kontextmenü im App-Design |
| `usage.ts` | Limits-Karten |
| `settings.ts` | Einstellungen (Schriftgröße, Shell, Benachrichtigungen) in localStorage |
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

## Rechte

`src-tauri/capabilities/default.json` gilt nur für die WebView `main`. Seiten in
Browser-Bereichen haben keinen Zugriff auf Tauri-Befehle.
