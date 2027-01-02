import { openUrl } from "@tauri-apps/plugin-opener";
import { focusView, peerOf, preferenceListeners, request, reveal } from "../../app/commands";
import { shortcutFor } from "../../app/shortcuts";
import { app, changed } from "../../app/store";
import { placeOf } from "../../domain/layout";
import { call } from "../../infra/host";
import { BrowserView } from "../browser/BrowserView";
import { TermView } from "../terminal/TermView";
import { termMenu } from "./menus";

/** Stands where another computer shows a browser. */
export interface NoteView {
  kind: "note";
  el: HTMLDivElement;
  mount(): void;
  focus(): void;
  dispose(): void;
}

export type View = TermView | BrowserView | NoteView;

/** The terminals and browsers of the tabs seen so far. */
export const views = new Map<string, View>();
const browserUrls = new Map<string, string>();
/** Address reports of a browser the host has not answered yet. */
const unanswered = new WeakMap<BrowserView, number>();

preferenceListeners.add((p) => {
  for (const view of views.values()) if (view.kind === "term") view.setFontSize(p.fontSize);
});

export function viewFor(tab: string): View | undefined {
  const existing = views.get(tab);
  if (existing) return existing;
  const host = app.host;
  const t = host?.tabs[tab];
  if (!host || !t) return;
  let view: View;
  if (t.kind === "browser" && t.peer) {
    const el = document.createElement("div");
    el.className = "pane note p-5 text-ink-muted";
    el.textContent = `This browser tab is on ${peerOf(t.peer)?.name ?? "the other computer"}: ${t.url}`;
    view = { kind: "note", el, mount() {}, focus() {}, dispose: () => el.remove() };
  } else if (t.kind === "browser") {
    browserUrls.set(tab, t.url);
    const browser: BrowserView = new BrowserView({
      url: t.url,
      onChange: () => {
        unanswered.set(browser, (unanswered.get(browser) ?? 0) + 1);
        call("tab.url", { tab, url: browser.url, title: browser.title })
          .catch(() => {})
          .finally(() => unanswered.set(browser, unanswered.get(browser)! - 1));
        changed();
      },
      onFocus: () => focusView(tab),
    });
    view = browser;
    queueMicrotask(changed);
  } else {
    const windows = !host.home.startsWith("/");
    view = new TermView({
      tab,
      windows,
      conpty: peerOf(t.peer)?.windows ?? windows,
      currentSize: () => app.host?.tabs[tab]?.size ?? null,
      fontSize: app.preferences.fontSize,
      isAppShortcut: (e) => shortcutFor(e) !== null,
      onFocus: () => focusView(tab),
      onLink: async (url) => (t.peer ? void openUrl(url) : reveal(await request("tab.link", { tab, url }))),
      onContextMenu: (v) => termMenu(v),
    });
  }
  views.set(tab, view);
  return view;
}

/** Disposes the views of tabs that are gone and follows the host's addresses. */
export function pruneViews() {
  const host = app.host;
  if (!host) return;
  for (const [tab, view] of views)
    if (!placeOf(host, tab)) {
      view.dispose();
      views.delete(tab);
      browserUrls.delete(tab);
      if (view.kind === "browser") queueMicrotask(changed);
    }
  for (const [tab, view] of views) {
    const url = host.tabs[tab]?.url;
    if (view.kind !== "browser" || !url || unanswered.get(view) || browserUrls.get(tab) === url) continue;
    browserUrls.set(tab, url);
    if (view.url !== url) view.navigate(url);
  }
}

/** Lets go of the terminals and keeps the browsers, whose pages would be gone. */
export function disposeTerminals() {
  for (const [tab, view] of views)
    if (view.kind !== "browser") {
      view.dispose();
      views.delete(tab);
    }
}

export function disposeViews() {
  for (const view of views.values()) view.dispose();
  views.clear();
  browserUrls.clear();
}

/** Takes a browser to a link at once: in the state alone, a late report of the page before would overwrite it. */
export function navigateView(tab: string, url: string) {
  const view = views.get(tab);
  if (view?.kind !== "browser") return;
  browserUrls.set(tab, url);
  view.navigate(url);
}

export function resizeView(tab: string, cols: number, rows: number) {
  const view = views.get(tab);
  if (view?.kind === "term") view.follow(cols, rows);
}

export function writeOutput(tab: string, data: Uint8Array) {
  const view = views.get(tab);
  if (view?.kind === "term") view.write(data);
}
