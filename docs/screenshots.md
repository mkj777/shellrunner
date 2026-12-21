# window-shot

Rendert das ganze shellrunner-Fenster headless: die echte App aus einem Worktree (`index.html`, `src/`),
nur Tauri und der Host sind nachgestellt. Es öffnet kein Fenster und berührt das installierte shellrunner nicht.

## Aufruf

```
node shot.mjs <worktree> <zielordner> [--only window,settings] [--data meine-daten.mjs] [--prefix nachher-] [--ref origin/main] [--size 1440x900]
```

- Der Worktree braucht `node_modules` (`pnpm install --frozen-lockfile`).
- **Vorher und Nachher:** einmal ohne `--ref` (der Worktree, wie er ist) und einmal mit `--ref origin/main`
  (der Stand dieses Commits, in einem Temp-Ordner, der danach verschwindet). Beide können gleichzeitig laufen.
- Exit-Code 1 heißt: In der Seite gab es einen Fehler. Meist fehlt dann eine Antwort in `answers`.

## Beispieldaten

Kopiere `data.mjs`, ändere die Kopie und gib sie mit `--data` an. Nur erfundene Namen, das Repo ist öffentlich.

- `state`: was der Host schickt (Workspaces, Accounts, Limits, Aufgaben, Computer). Typen: `src/domain/types.ts`.
- `place`: Breite der Seitenleiste, aktiver Workspace, eingeklappte Computer.
- `screens`: Text je Terminal, nach Tab-ID (`p` + Workspace-ID), mit ANSI-Farben; `*` gilt für alle anderen.
- `answers`: Antworten auf Anfragen an den Host, nach Methode. Was fehlt, wird mit `null` beantwortet.
- `shots`: ein Bild je Eintrag. Die Funktion bekommt die Playwright-Seite und bringt das Fenster in den gewünschten Zustand.

## Einstellungen, Aufgaben und anderes öffnen

Fertige Einträge in `shots`: `window`, `drag`, `settings`, `tasks`.

- Einstellungen: `page.getByRole("button", { name: "Settings" }).click()`; danach im Dialog weiterklicken.
- Aufgabenliste: erscheint, sobald `state.tasks` nicht leer ist. Entweder dort eintragen oder wie in `tasks` mit
  `window.__state({ tasks: [...] })` nachschicken. So lässt sich jeder Teil von `state` ändern, auch `calls`.
- Was die App an den Host geschickt hat, steht in `window.__sent`.

Bewegungen stehen still (`reducedMotion`). Browser-Tabs bleiben leer, sie sind native Fenster von Tauri.
