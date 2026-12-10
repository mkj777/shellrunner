import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { call } from "./host";
import { icons } from "./icons";

const QUERY_REPLY = /^\x1b\[([?>=]?[\d;]*[Rc]|0n)$/;
const REPORT = /^\x1b(\[([IO]|<[\d;]+[Mm]|\??[\d;]*\$y)|\][\s\S]*(\x07|\x1b\\)|P[\s\S]*\x1b\\)$/;

export const theme = {
  background: "#1e1e1e",
  foreground: "#d6d6d6",
  cursor: "#d6d6d6",
  cursorAccent: "#1e1e1e",
  selectionBackground: "#3a4a63",
  black: "#1e1e1e",
  red: "#f27474",
  green: "#7dd47d",
  yellow: "#f0c454",
  blue: "#6ab0f3",
  magenta: "#c792ea",
  cyan: "#66d9d9",
  white: "#d6d6d6",
  brightBlack: "#7a7a7a",
  brightRed: "#ff8a8a",
  brightGreen: "#94e494",
  brightYellow: "#ffd76e",
  brightBlue: "#86c1ff",
  brightMagenta: "#d7a8ff",
  brightCyan: "#7ee8e8",
  brightWhite: "#ffffff",
};

export interface TermOptions {
  tab: string;
  windows: boolean;
  /** Whether the terminal itself runs on Windows. */
  conpty: boolean;
  /** The size of a terminal another computer owns; it is never resized from here. */
  fixedSize?: () => [number, number] | null;
  fontSize: number;
  isAppShortcut: (e: KeyboardEvent) => boolean;
  onFocus: () => void;
  onLink: (uri: string) => void;
  onContextMenu: (view: TermView) => void;
}

const FONT = '"Cascadia Mono", "JetBrains Mono", Menlo, Consolas, monospace';
let measureCtx: CanvasRenderingContext2D | null = null;

/** Letter spacing that rounds the cell width to whole device pixels. */
function cellRounding(fontSize: number): number {
  measureCtx ??= document.createElement("canvas").getContext("2d");
  if (!measureCtx) return 0;
  measureCtx.font = `${fontSize}px ${FONT}`;
  const w = measureCtx.measureText("W").width * window.devicePixelRatio;
  return w - Math.floor(w) >= 0.5 ? 1 : 0;
}

/** A dropped path, quoted for the shell. */
export function quotePath(p: string, windows: boolean): string {
  if (windows) return /[\s'`$&()@{};,]/.test(p) ? `'${p.replace(/'/g, "''")}'` : p;
  return /^[\w@%+=:,./-]+$/.test(p) ? p : `'${p.replace(/'/g, `'\\''`)}'`;
}

const live = new Set<TermView>();
const refitAll = () => live.forEach((v) => v.scheduleFit());
document.fonts.addEventListener("loadingdone", refitAll);
(function watchScale() {
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      refitAll();
      watchScale();
    },
    { once: true },
  );
})();

/** Shows one terminal of the session host. */
export class TermView {
  readonly kind = "term" as const;
  readonly el: HTMLDivElement;
  readonly term: Terminal;
  private fit = new FitAddon();
  private opened = false;
  private attached = false;
  private disposed = false;
  private size = "";
  private messages: { from: string; text: string; hint: string }[] = [];
  private msgEl: HTMLElement | null = null;
  private fitQueued = false;

  constructor(private opts: TermOptions) {
    this.el = document.createElement("div");
    this.el.className = opts.fixedSize ? "pane term foreign" : "pane term";
    this.el.dataset.tab = opts.tab;
    this.term = new Terminal({
      fontFamily: FONT,
      fontSize: opts.fontSize,
      lineHeight: 1.2,
      cursorBlink: true,
      cursorStyle: "bar",
      allowProposedApi: true,
      scrollback: 20000,
      theme,
      windowsPty: opts.conpty ? { backend: "conpty", buildNumber: 26100 } : undefined,
    });
    this.term.loadAddon(this.fit);
    this.term.loadAddon(new WebLinksAddon((e, uri) => (e.ctrlKey || e.metaKey ? openUrl(uri) : this.opts.onLink(uri))));
    this.term.onData((d) => {
      if (!QUERY_REPLY.test(d)) this.send(d, !REPORT.test(d));
    });
    this.term.attachCustomKeyEventHandler((e) => this.handleKey(e));
    this.el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      this.opts.onContextMenu(this);
    });
    this.el.addEventListener("focusin", () => this.opts.onFocus());
    new ResizeObserver(() => this.scheduleFit()).observe(this.el);
    live.add(this);
  }

  get tab(): string {
    return this.opts.tab;
  }

  write(data: Uint8Array) {
    if (!this.disposed) this.term.write(data);
  }

  send(data: string, user = true) {
    if (!this.disposed) call("term.input", { tab: this.tab, data, user }).catch(() => {});
  }

  mount() {
    if (this.opened) return this.scheduleFit();
    if (!this.el.isConnected || !this.el.offsetWidth) return;
    this.opened = true;
    const body = document.createElement("div");
    body.className = "term-body";
    this.el.appendChild(body);
    this.term.open(body);
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose());
      this.term.loadAddon(gl);
    } catch {}
    this.fitNow();
    this.attach();
  }

  private async attach() {
    try {
      await call("term.attach", { tab: this.tab });
      this.attached = true;
    } catch (e) {
      this.term.write(`\r\n\x1b[31m${e}\x1b[0m\r\n`);
    }
  }

  scheduleFit() {
    if (this.fitQueued) return;
    this.fitQueued = true;
    requestAnimationFrame(() => {
      this.fitQueued = false;
      if (this.opened) this.fitNow();
      else this.mount();
    });
  }

  private fitNow() {
    if (this.disposed) return;
    this.snapCells();
    if (!this.el.offsetWidth || !this.el.offsetHeight) return;
    if (this.opts.fixedSize) {
      const [cols, rows] = this.opts.fixedSize() ?? [this.term.cols, this.term.rows];
      if (cols !== this.term.cols || rows !== this.term.rows) this.term.resize(cols, rows);
      return;
    }
    this.fit.fit();
    const size = `${this.term.cols}x${this.term.rows}`;
    if (size === this.size) return;
    this.size = size;
    call("term.resize", { tab: this.tab, cols: this.term.cols, rows: this.term.rows }).catch(() => (this.size = ""));
  }

  focus() {
    this.term.focus();
  }

  showMessage(from: string, text: string, hint: string) {
    this.messages.push({ from, text, hint });
    this.renderMessages();
  }

  clearMessages() {
    this.messages = [];
    this.renderMessages();
  }

  private renderMessages() {
    if (!this.messages.length) {
      this.msgEl?.remove();
      this.msgEl = null;
      return;
    }
    if (!this.msgEl) {
      this.msgEl = document.createElement("div");
      this.msgEl.className = "pane-msgs";
      this.msgEl.addEventListener("click", (e) => {
        const close = (e.target as HTMLElement).closest<HTMLElement>("[data-msg-close]");
        if (!close) return;
        this.messages.splice(Number(close.dataset.msgClose), 1);
        this.renderMessages();
      });
      this.el.appendChild(this.msgEl);
    }
    const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
    this.msgEl.innerHTML = this.messages
      .slice(-3)
      .map((m, i, shown) => {
        const index = this.messages.length - shown.length + i;
        return `<div class="pane-msg" role="status">
        <div class="pane-msg-head"><span class="pane-msg-icon">${icons.message}</span><span class="pane-msg-from">${esc(m.from)}</span>
          <button class="xb" data-msg-close="${index}" title="Hide">${icons.close}</button></div>
        <div class="pane-msg-text">${esc(m.text)}</div>
        <div class="pane-msg-hint">${esc(m.hint)}</div></div>`;
      })
      .join("");
  }

  setFontSize(px: number) {
    this.term.options.fontSize = px;
    this.scheduleFit();
  }

  private snapCells() {
    const ls = cellRounding(this.term.options.fontSize ?? 14);
    if (this.term.options.letterSpacing !== ls) this.term.options.letterSpacing = ls;
  }

  copySelection() {
    if (!this.term.hasSelection()) return;
    writeText(this.term.getSelection());
    this.term.clearSelection();
  }

  dropPaths(paths: string[]) {
    const text = paths.map((p) => quotePath(p, this.opts.windows)).join(" ");
    if (text) this.term.paste(text + " ");
    this.focus();
  }

  async paste() {
    const text = await readText().catch(() => "");
    if (text) this.term.paste(text);
    else this.send("\x16");
  }

  private handleKey(e: KeyboardEvent): boolean {
    if (this.opts.isAppShortcut(e)) return false;
    const mod = this.opts.windows ? e.ctrlKey && !e.metaKey : e.metaKey && !e.ctrlKey;
    const key = e.key.toLowerCase();
    if (mod && !e.altKey && key === "c" && (e.shiftKey || this.term.hasSelection())) {
      if (e.type === "keydown") this.copySelection();
      return false;
    }
    if (mod && !e.altKey && key === "v") {
      if (e.type === "keydown") {
        e.preventDefault();
        this.paste();
      }
      return false;
    }
    if (e.key === "Enter" && e.shiftKey && !e.ctrlKey && !e.altKey) {
      if (e.type === "keydown") this.send("\x1b\r");
      return false;
    }
    if (e.key === "F3" && (e.shiftKey || e.ctrlKey || e.altKey)) {
      if (e.type === "keydown") {
        e.preventDefault();
        this.send(`\x1b[1;${1 + Number(e.shiftKey) + 2 * Number(e.altKey) + 4 * Number(e.ctrlKey)}R`);
      }
      return false;
    }
    return true;
  }

  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    live.delete(this);
    if (this.attached) call("term.detach", { tab: this.tab }).catch(() => {});
    this.term.dispose();
    this.el.remove();
  }
}
