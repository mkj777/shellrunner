import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isMac } from "../../infra/platform";

export interface BrowserOptions {
  url: string;
  onChange: () => void;
  onFocus: () => void;
}

const byLabel = new Map<string, BrowserView>();
listen<{ label: string; url: string; loading: boolean }>("browser-nav", (e) => byLabel.get(e.payload.label)?.setUrl(e.payload.url, e.payload.loading));
listen<{ label: string; title: string }>("browser-title", (e) => byLabel.get(e.payload.label)?.setTitle(e.payload.title));

let suppressed = false;
export function suppressBrowsers(on: boolean) {
  suppressed = on;
  for (const b of byLabel.values()) b.sync();
}
let occluder: DOMRect | null = null;
export function setOccluder(r: DOMRect | null) {
  occluder = r;
  for (const b of byLabel.values()) b.sync();
}
export function syncBrowsers() {
  for (const b of byLabel.values()) b.sync();
}
window.addEventListener("resize", syncBrowsers);

let counter = 0;

export class BrowserView {
  readonly kind = "browser" as const;
  readonly el: HTMLDivElement;
  readonly label = `b${Date.now().toString(36)}${++counter}`;
  url: string;
  private pageTitle = "";
  private loading = false;
  /** Where the address bar is drawn into. */
  readonly bar: HTMLDivElement;
  private surface: HTMLDivElement;
  private created = false;
  private creating = false;
  private shown = true;
  private lastRect = "";
  private disposed = false;

  constructor(private opts: BrowserOptions) {
    this.url = opts.url;
    this.el = document.createElement("div");
    this.el.className = "pane browser";
    this.bar = this.el.appendChild(document.createElement("div"));
    this.surface = this.el.appendChild(document.createElement("div"));
    this.surface.className = "b-surface";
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
    const framed = !isMac && !document.getElementById("app")?.classList.contains("maximized");
    const inset = (atEdge: boolean) => (framed && atEdge ? 4 : 0);
    const left = inset(r.left <= 2);
    const right = inset(r.right >= window.innerWidth - 2);
    const bottom = inset(r.bottom >= window.innerHeight - 2);
    return { x: r.left + left, y: r.top, w: Math.max(0, r.width - left - right), h: Math.max(0, r.height - bottom) };
  }

  private async create() {
    this.creating = true;
    const r = this.rect();
    try {
      const opening = this.url;
      await invoke("browser_open", { label: this.label, url: opening, ...r });
      byLabel.set(this.label, this);
      this.created = true;
      this.shown = true;
      if (this.disposed) return this.dispose();
      if (this.url !== opening) this.navigate(this.url);
      this.lastRect = "";
      this.sync();
      if (this.url === "about:blank") this.focusAddress();
    } catch (err) {
      this.surface.textContent = String(err);
    } finally {
      this.creating = false;
    }
  }

  /** Moves the native WebView onto its placeholder, or hides it. */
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
    if (this.created) invoke("browser_navigate", { label: this.label, url }).catch((e) => console.warn(e));
    this.opts.onChange();
  }

  setUrl(url: string, loading: boolean) {
    if (url) this.url = url;
    this.loading = loading;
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
    else this.focusAddress();
  }

  private focusAddress() {
    this.bar.querySelector("input")?.focus();
  }

  dispose() {
    this.disposed = true;
    byLabel.delete(this.label);
    if (this.created) invoke("browser_close", { label: this.label }).catch(() => {});
    this.el.remove();
  }
}
