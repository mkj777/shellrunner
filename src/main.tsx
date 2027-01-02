import "@xterm/xterm/css/xterm.css";
import "./styles/index.css";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { listen } from "@tauri-apps/api/event";
import { closeTab, focusedTab, inChats, reportFocus } from "./app/commands";
import { hideWindow, noteHidden, quitShellrunner, startSession } from "./app/session";
import { shortcutFor } from "./app/shortcuts";
import { app, changed, closeMenu } from "./app/store";
import { startUpdateChecks } from "./app/updates";
import { syncBrowsers } from "./features/browser/BrowserView";
import { disposeViews, navigateView, pruneViews, resizeView, views, writeOutput } from "./features/workspaces/views";
import { call } from "./infra/host";
import { isMac } from "./infra/platform";

const root = document.getElementById("app")!;

window.addEventListener(
  "keydown",
  (e) => {
    if (app.dialog || (!inChats() && (e.target as HTMLElement).matches?.("input"))) return;
    const run = shortcutFor(e);
    if (!run) return;
    e.preventDefault();
    e.stopPropagation();
    closeMenu();
    run();
  },
  true,
);
document.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input, textarea, .feed")) e.preventDefault();
});
window.addEventListener("focus", reportFocus);
window.addEventListener("blur", () => {
  closeMenu();
  reportFocus();
});
window.addEventListener("resize", closeMenu);

getCurrentWebview().onDragDropEvent((e) => {
  if (e.payload.type !== "drop" || !e.payload.paths.length) return;
  const scale = isMac ? 1 : devicePixelRatio;
  const x = e.payload.position.x / scale;
  const y = e.payload.position.y / scale;
  const tab = document.elementFromPoint(x, y)?.closest<HTMLElement>(".term")?.dataset.tab;
  const view = tab ? views.get(tab) : undefined;
  if (view?.kind === "term" && !app.host?.tabs[tab!]?.peer) view.dropPaths(e.payload.paths);
});

const win = getCurrentWindow();
const syncMaximized = async () => {
  app.maximized = await win.isMaximized();
  root.classList.toggle("maximized", app.maximized);
  changed();
  syncBrowsers();
};
win.onResized(syncMaximized);
syncMaximized();

listen("close-tab", () => {
  const tab = inChats() ? null : focusedTab();
  if (app.dialog) return;
  if (tab) closeTab(tab);
  else win.close();
});

listen("quit", quitShellrunner);
listen("window-hidden", noteHidden);

if (!isMac)
  win.onCloseRequested((e) => {
    e.preventDefault();
    hideWindow();
  });

createRoot(root).render(<App />);
startUpdateChecks(startSession({ output: writeOutput, resize: resizeView, navigate: navigateView, reset: disposeViews, prune: pruneViews }));

if (import.meta.env.DEV)
  Object.assign(window, {
    __shellrunnerTest: {
      state: () => app.host,
      call,
      focused: () => focusedTab(),
      /** Draws a terminal from scratch, or only holds its cursor still. */
      repaint(tab: string, scratch: boolean) {
        const view = views.get(tab);
        if (view?.kind !== "term") return;
        view.term.options.cursorBlink = false;
        if (!scratch) return;
        // A change of size rebuilds this terminal's picture and leaves the others alone.
        const { cols, rows } = view.term;
        view.term.resize(cols, rows + 1);
        view.term.resize(cols, rows);
      },
      view(tab: string) {
        const view = views.get(tab);
        if (view?.kind !== "term") return null;
        const b = view.term.buffer.active;
        const lines: string[] = [];
        for (let i = b.viewportY; i < b.viewportY + view.term.rows; i++) {
          const line = b.getLine(i);
          const text = line?.translateToString(false) ?? "";
          if (line?.isWrapped && lines.length) lines[lines.length - 1] += text;
          else lines.push(text);
        }
        return { cols: view.term.cols, rows: view.term.rows, lines: lines.map((l) => l.trimEnd()) };
      },
      screen(tab: string, lines = 40): string {
        const view = views.get(tab);
        if (view?.kind !== "term") return "";
        const b = view.term.buffer.active;
        const out: string[] = [];
        for (let i = Math.max(0, b.baseY + b.cursorY - lines + 1); i <= b.baseY + b.cursorY; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
        return out.join("\n");
      },
    },
  });
