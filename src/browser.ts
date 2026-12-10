import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { icons } from "./icons";

export interface BrowserOptions {
  url: string;
  cwd: string;
  onChange: () => void;
  onFocus: () => void;
  onClose: () => void;
}

const byLabel = new Map<string, BrowserView>();
listen<{ label: string; url: string; loading: boolean }>("browser-nav", (e) => byLabel.get(e.payload.label)?.setUrl(e.payload.url, e.payload.loading));
listen<{ label: string; title: string }>("browser-title", (e) => byLabel.get(e.payload.label)?.setTitle(e.payload.title));

/** While true (e.g. a dialog is open), all browsers are hidden */
let suppressed = false;
export function suppressBrowsers(on: boolean) {
  suppressed = on;
  for (const b of byLabel.values()) b.sync();
}
/** Area of an HTML element above the browsers (e.g. a context menu): hide the browsers it covers */
let occluder: DOMRect | null = null;
export function setOccluder(r: DOMRect | null) {
  occluder = r;
  for (const b of byLabel.values()) b.sync();
}
export function syncBrowsers() {
  for (const b of byLabel.values()) b.sync();
}
window.addEventListener("resize", syncBrowsers);

/** Turn address bar input into a URL */
export function toUrl(input: string): string {
  const s = input.trim();
  if (!s) return "about:blank";
  if (/^(https?|file|about):/i.test(s)) return s;
  if (/^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i.test(s)) return `http://${s}`;
  if (!/\s/.test(s) && /^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(s)) return `https://${s}`;
  return `https://www.google.com/search?q=${encodeURIComponent(s)}`;
}

let counter = 0;

export class BrowserView {
  readonly kind = "browser" as const;
  customName: string | null = null;
  readonly el: HTMLDivElement;
  readonly label = `b${Date.now().toString(36)}${++counter}`;
  url: string;
  cwd: string;
  busy = false;
  readonly isClaude = false;
  private pageTitle = "";
  private loading = false;
  private surface: HTMLDivElement;
  private input: HTMLInputElement;
  private reloadBtn: HTMLButtonElement;
  private created = false;
  private creating = false;
  private shown = true;
  private lastRect = "";
  private disposed = false;

  constructor(private opts: BrowserOptions) {
    this.url = opts.url;
    this.cwd = opts.cwd;
    this.el = document.createElement("div");
    this.el.className = "pane browser";
    this.el.innerHTML = `
      <div class="b-bar">
        <button class="ib sm" data-b="back" title="Back">${icons.back}</button>
        <button class="ib sm" data-b="forward" title="Forward">${icons.forward}</button>
        <button class="ib sm" data-b="reload" title="Reload">${icons.refresh}</button>
        <input class="input b-url" spellcheck="false" placeholder="Address or search" />
        <button class="ib sm" data-b="external" title="Open in default browser">${icons.external}</button>
        <button class="ib sm" data-b="close" title="Close browser">${icons.close}</button>
      </div>
      <div class="b-surface"></div>`;
    this.surface = this.el.querySelector(".b-surface")!;
    this.input = this.el.querySelector(".b-url")!;
    this.reloadBtn = this.el.querySelector('[data-b="reload"]')!;
    this.input.value = this.url;

    this.el.addEventListener("click", (e) => {
      const act = (e.target as HTMLElement).closest<HTMLElement>("[data-b]")?.dataset.b;
      if (!act) return;
      if (act === "external") openUrl(this.url);
      else if (act === "close") this.opts.onClose();
      else invoke("browser_action", { label: this.label, action: act }).catch(() => {});
    });
    this.input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        this.navigate(toUrl(this.input.value));
        invoke("browser_focus", { label: this.label }).catch(() => {});
      } else if (e.key === "Escape") {
        this.input.value = this.url;
        this.input.blur();
      }
    });
    this.input.addEventListener("focus", () => this.input.select());
    this.el.addEventListener("pointerdown", () => this.opts.onFocus());
    new ResizeObserver(() => this.sync()).observe(this.surface);
  }

  get title(): string {
    if (this.pageTitle) return this.pageTitle;
    try {
      return new URL(this.url).host || "Browser";
    } catch {
      return "Browser";
    }
  }

  mount() {
    if (!this.created && !this.creating) this.create();
    else this.sync();
  }

  private rect() {
    const r = this.surface.getBoundingClientRect();
    // The native WebView is square and sits above the HTML: leave some room at every window
    // edge so it does not cover the rounded corners and the resize handles stay free
    // (maximized windows have neither).
    const framed = !document.getElementById("app")?.classList.contains("maximized");
    const inset = (atEdge: boolean) => (framed && atEdge ? 4 : 0);
    const left = inset(r.left <= 2);
    const right = inset(r.right >= window.innerWidth - 2);
    const bottom = inset(r.bottom >= window.innerHeight - 2);
    // 0 instead of 1 as the minimum, so sync() hides a collapsed pane
    return { x: r.left + left, y: r.top, w: Math.max(0, r.width - left - right), h: Math.max(0, r.height - bottom) };
  }

  private async create() {
    this.creating = true;
    const r = this.rect();
    try {
      await invoke("browser_open", { label: this.label, url: this.url, ...r });
      byLabel.set(this.label, this);
      this.created = true;
      this.shown = true;
      if (this.disposed) return this.dispose();
      this.lastRect = "";
      this.sync();
      if (this.url === "about:blank") this.input.focus();
    } catch (err) {
      this.surface.textContent = String(err);
    } finally {
      this.creating = false;
    }
  }

  /** Move the native WebView onto its placeholder, or show/hide it */
  sync() {
    if (!this.created || this.disposed) return;
    const r = this.rect();
    const covered = !!occluder && occluder.left < r.x + r.w && occluder.right > r.x && occluder.top < r.y + r.h && occluder.bottom > r.y;
    const visible = !suppressed && !covered && this.el.isConnected && this.surface.offsetParent !== null && r.w > 0 && r.h > 0;
    if (visible) {
      const key = `${r.x},${r.y},${r.w},${r.h}`;
      if (key !== this.lastRect) {
        this.lastRect = key;
        invoke("browser_bounds", { label: this.label, ...r }).catch(() => {});
      }
    }
    if (visible !== this.shown) {
      this.shown = visible;
      invoke("browser_visible", { label: this.label, visible }).catch(() => {});
    }
  }

  navigate(url: string) {
    this.url = url;
    this.input.value = url;
    if (this.created) invoke("browser_navigate", { label: this.label, url }).catch((e) => console.warn(e));
    this.opts.onChange();
  }

  setUrl(url: string, loading: boolean) {
    if (url) this.url = url;
    this.loading = loading;
    this.reloadBtn.classList.toggle("spinning", loading);
    if (document.activeElement !== this.input) this.input.value = this.url;
    this.opts.onChange();
  }

  setTitle(t: string) {
    this.pageTitle = t;
    this.opts.onChange();
  }

  get isLoading() {
    return this.loading;
  }

  focus() {
    if (this.created) invoke("browser_focus", { label: this.label }).catch(() => {});
    else this.input.focus();
  }

  dispose() {
    this.disposed = true;
    byLabel.delete(this.label);
    if (this.created) invoke("browser_close", { label: this.label }).catch(() => {});
    this.el.remove();
  }
}
