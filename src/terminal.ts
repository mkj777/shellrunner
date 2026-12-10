import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { icons } from "./icons";

const AUTO_REPLY = /^\x1b(\[[IO]|\[\??[\d;]*R|\[[?>=]?[\d;]*c|\][\s\S]*(\x07|\x1b\\)|P[\s\S]*\x1b\\)$/;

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

export type ShellSpec = { kind: "wsl"; distro: string } | { kind: "gitbash" } | { kind: "pwsh" } | { kind: "powershell" } | { kind: "cmd" };

export interface TermOptions {
  cwd: string;
  session?: string;
  pane: string;
  configDir: string | null;
  shell: ShellSpec;
  fontSize: number;
  isAppShortcut: (e: KeyboardEvent) => boolean;
  onChange: () => void;
  onNotify: (kind: "done" | "input", title: string | null, body: string | null) => void;
  onExit: () => void;
  onFocus: () => void;
  onLink: (uri: string, e: MouseEvent) => void;
  onContextMenu: (view: TermView) => void;
}

const SPINNER = /^[⠀-⣿✳✻✽✶✢·*•◐◓◑◒]+\s*/u;

const SUDO_MARK = 'To run a command as administrator (user "root")';
const SUDO_HINT =
  /To run a command as administrator \(user "root"\), use "sudo <command>"\.\r?\nSee "man sudo_root" for details\.(?:\r?\n(?:\r?\n)?|\x1b\[(\d+);1H)/;
const SUDO_ROWS = 3;
const SUDO_MAX = 128;

/** Hides Ubuntu's sudo notice when a shell starts. */
class SudoHintFilter {
  active = true;
  private buf = "";
  private decoder = new TextDecoder();
  private timer: number;

  constructor(private write: (s: string) => void) {
    this.timer = window.setTimeout(() => this.finish(), 5000);
  }

  push(data: string | ArrayBuffer | Uint8Array) {
    const text = typeof data === "string" ? data : this.decoder.decode(data, { stream: true });
    if (!this.active) {
      if (text) this.write(text);
      return;
    }
    this.buf += text;
    const m = SUDO_HINT.exec(this.buf);
    if (m) {
      const row = m[1] ? Number(m[1]) - SUDO_ROWS : 0;
      const jump = row > 1 ? `\x1b[${row};1H` : m[1] ? "\x1b[1;1H" : "";
      this.buf = this.buf.slice(0, m.index) + jump + this.buf.slice(m.index + m[0].length);
      this.finish();
      return;
    }
    let hold = this.buf.indexOf(SUDO_MARK);
    if (hold >= 0 && this.buf.length - hold > SUDO_MAX) {
      this.finish();
      return;
    }
    if (hold < 0) {
      hold = this.buf.length;
      for (let n = Math.min(SUDO_MARK.length - 1, this.buf.length); n > 0; n--) {
        if (SUDO_MARK.startsWith(this.buf.slice(-n))) {
          hold = this.buf.length - n;
          break;
        }
      }
    }
    if (hold > 0) {
      this.write(this.buf.slice(0, hold));
      this.buf = this.buf.slice(hold);
    }
  }

  cancel() {
    this.active = false;
    clearTimeout(this.timer);
    this.buf = "";
  }

  private finish() {
    if (!this.active) return;
    this.active = false;
    clearTimeout(this.timer);
    const rest = this.buf;
    this.buf = "";
    if (rest) this.write(rest);
  }
}

const FONT = '"Cascadia Mono", "JetBrains Mono", Consolas, monospace';
let measureCtx: CanvasRenderingContext2D | null = null;

/** Letter spacing that rounds the cell width to whole device pixels. */
function cellRounding(fontSize: number): number {
  measureCtx ??= document.createElement("canvas").getContext("2d");
  if (!measureCtx) return 0;
  measureCtx.font = `${fontSize}px ${FONT}`;
  const w = measureCtx.measureText("W").width * window.devicePixelRatio;
  return w - Math.floor(w) >= 0.5 ? 1 : 0;
}

const byPty = new Map<number, TermView>();
listen<{ id: number }>("pty-exit", (e) => byPty.get(e.payload.id)?.handleExit());

const refitAll = () => byPty.forEach((v) => v.scheduleFit());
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

let lastSize = { cols: 80, rows: 24 };

let uid = 0;

/** A Windows path as the given shell spells it. */
export function shellPath(p: string, kind: ShellSpec["kind"]): string {
  if (kind === "pwsh" || kind === "powershell" || kind === "cmd") return p;
  const unc = p.match(/^\\\\(?:wsl\.localhost|wsl\$)\\[^\\]+(\\.*)?$/i);
  if (unc && kind === "wsl") return (unc[1] ?? "\\").replace(/\\/g, "/");
  const drive = p.match(/^([A-Za-z]):(\\.*)?$/);
  if (drive) return `${kind === "wsl" ? "/mnt" : ""}/${drive[1].toLowerCase()}${(drive[2] ?? "").replace(/\\/g, "/")}`;
  return p.replace(/\\/g, "/");
}

function quotePath(p: string, kind: ShellSpec["kind"]): string {
  if (kind === "cmd") return /[\s&()^|<>%!,;=]/.test(p) ? `"${p}"` : p;
  if (kind === "pwsh" || kind === "powershell") return /[\s'`$&()@{};,]/.test(p) ? `'${p.replace(/'/g, "''")}'` : p;
  return /^[\w@%+=:,./-]+$/.test(p) ? p : `'${p.replace(/'/g, `'\\''`)}'`;
}

export class TermView {
  readonly kind = "term" as const;
  customName: string | null = null;
  readonly uid = ++uid;
  readonly el: HTMLDivElement;
  readonly term: Terminal;
  private fit = new FitAddon();
  private ptyId: number | null = null;
  private ptySize = "";
  private opened = false;
  private exited = false;
  private pending = "";
  private hush: SudoHintFilter | null = null;
  private rawTitle = "";
  cwd: string;
  busy = false;
  isClaude = false;
  attention = false;
  private messages: { from: string; text: string; hint: string }[] = [];
  private msgEl: HTMLElement | null = null;
  private lastInputAt = 0;
  private draft = false;
  private typeQueue: { line: string; at: number; dropIfTyped: boolean; valid: () => Promise<boolean> }[] = [];
  private typeTimer = 0;

  constructor(private opts: TermOptions) {
    this.cwd = opts.cwd;
    this.el = document.createElement("div");
    this.el.className = "pane term";
    this.term = new Terminal({
      fontFamily: FONT,
      fontSize: opts.fontSize,
      lineHeight: 1.2,
      cursorBlink: true,
      cursorStyle: "bar",
      allowProposedApi: true,
      scrollback: 20000,
      theme,
      windowsPty: { backend: "conpty", buildNumber: 26100 },
    });
    this.term.loadAddon(this.fit);
    this.term.loadAddon(new WebLinksAddon((e, uri) => (e.ctrlKey ? openUrl(uri) : this.opts.onLink(uri, e))));

    this.term.onTitleChange((t) => {
      this.rawTitle = t;
      const wasBusy = this.busy;
      this.isClaude = /^[⠀-⣿✳✻✽✶✢]/u.test(t);
      this.busy = /^[⠀-⣿]/u.test(t);
      this.opts.onChange();
      if (wasBusy && !this.busy) this.opts.onNotify("done", null, null);
    });
    this.term.onBell(() => this.opts.onNotify("input", null, null));
    this.term.onData((d) => {
      if (!AUTO_REPLY.test(d)) {
        this.clearAttention();
        this.typed(d);
      }
      this.send(d);
    });

    const parser = this.term.parser;
    parser.registerOscHandler(9, (data) => {
      if (data.startsWith("9;")) {
        this.cwd = data.slice(2).replace(/^"|"$/g, "");
        this.opts.onChange();
      } else if (!data.startsWith("4;")) {
        this.opts.onNotify("input", null, data);
      }
      return true;
    });
    parser.registerOscHandler(777, (data) => {
      const [kind, title, ...body] = data.split(";");
      if (kind === "notify") this.opts.onNotify("input", title ?? null, body.join(";") || null);
      return true;
    });
    parser.registerOscHandler(7, (data) => {
      const m = data.match(/^file:\/\/[^/]*(\/.*)$/s);
      if (!m) return true;
      let p = m[1];
      try {
        p = decodeURIComponent(p);
      } catch {}
      const drive = this.opts.shell.kind === "wsl" ? null : p.match(/^\/([A-Za-z])(?::)?(\/.*)?$/s);
      this.cwd = drive ? `${drive[1].toUpperCase()}:${(drive[2] ?? "/").replace(/\//g, "\\")}` : p;
      this.opts.onChange();
      return true;
    });

    this.term.attachCustomKeyEventHandler((e) => this.handleKey(e));
    this.el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      this.opts.onContextMenu(this);
    });
    this.el.addEventListener("focusin", () => this.opts.onFocus());

    new ResizeObserver(() => this.scheduleFit()).observe(this.el);
  }

  get title(): string {
    const t = this.rawTitle.replace(SPINNER, "").trim();
    if (
      !t ||
      /\.exe$/i.test(t) ||
      /^[A-Za-z]:\\/.test(t) ||
      /^Administrator:/.test(t) ||
      /^[^\s@]+@[^\s:]+:/.test(t) ||
      /^(MINGW|MSYS|UCRT|CLANG)\w*:/.test(t)
    )
      return "";
    return t;
  }

  get pane(): string {
    return this.opts.pane;
  }

  showMessage(from: string, text: string, hint: string) {
    this.messages.push({ from, text, hint });
    this.renderMessages();
  }

  private typed(d: string) {
    this.lastInputAt = Date.now();
    this.draft = !/[\r\x03]$/.test(d);
  }

  get hasDraft(): boolean {
    return this.draft;
  }

  /** Whether the input is empty and untouched since `since`. */
  canWake(since: number): boolean {
    return !this.draft && this.lastInputAt < since;
  }

  /** Types a line and Enter once the input is free and `valid` still holds. */
  typeLine(line: string, valid: () => Promise<boolean>, dropIfTyped = false) {
    this.typeQueue.push({ line: line.replace(/[\x00-\x1f\x7f]+/g, " "), at: Date.now(), dropIfTyped, valid });
    this.flushTyping();
  }

  private async flushTyping(): Promise<void> {
    clearTimeout(this.typeTimer);
    if (!this.typeQueue.length || this.exited) return;
    const next = this.typeQueue[0];
    if (next.dropIfTyped && this.lastInputAt > next.at) {
      this.typeQueue.shift();
      return this.flushTyping();
    }
    const wait = this.lastInputAt + 15_000 - Date.now();
    if (wait > 0 || this.draft) {
      this.typeTimer = window.setTimeout(() => this.flushTyping(), Math.max(wait, 1000) + 100);
      return;
    }
    const ok = await next.valid().catch(() => false);
    if (this.typeQueue[0] !== next) return;
    if (!ok || this.exited || this.draft || (next.dropIfTyped && this.lastInputAt > next.at)) {
      this.typeQueue.shift();
      return this.flushTyping();
    }
    this.typeQueue.shift();
    this.send(next.line);
    this.typeTimer = window.setTimeout(() => {
      this.send("\r");
      this.typeTimer = window.setTimeout(() => this.flushTyping(), 1500);
    }, 300);
  }

  screenText(lines = 30): string {
    const b = this.term.buffer.active;
    const end = b.baseY + b.cursorY;
    const out: string[] = [];
    for (let i = Math.max(0, end - lines + 1); i <= end; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
    return out.join("\n");
  }

  /** Answers Claude Code's question about copying a session of another account. */
  async confirmSessionCopy(timeout = 90_000): Promise<void> {
    const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
    const start = Date.now();
    let seen = false;
    while (!this.exited && Date.now() - start < timeout) {
      if (this.busy) return;
      if (!seen && Date.now() - start > 20_000) return;
      const screen = this.screenText(25);
      const marked = screen.split("\n").filter((l) => /^\s*❯ /.test(l)).pop() ?? "";
      const selected = marked.replace(/^\s*❯\s*/, "");
      if (screen.includes("This session belongs to another account")) {
        seen = true;
        this.send(selected.startsWith("Copy to") ? "\r" : "\x1b[B");
        await sleep(600);
        continue;
      }
      if (screen.includes("Copy this session to")) {
        seen = true;
        this.send(selected.startsWith("Continue") ? "\r" : "\x1b[A");
        await sleep(600);
        continue;
      }
      await sleep(500);
    }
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

  get shellKind(): ShellSpec["kind"] {
    return this.opts.shell.kind;
  }

  get session(): string | undefined {
    return this.opts.session;
  }

  get exitedAlready() {
    return this.exited;
  }

  mount() {
    if (this.opened) {
      this.scheduleFit();
      return;
    }
    this.opened = true;
    const body = document.createElement("div");
    body.className = "term-body";
    this.el.appendChild(body);
    this.term.open(body);
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose());
      this.term.loadAddon(gl);
    } catch {
    }
    this.fitNow();
    if (this.el.offsetWidth === 0) this.term.resize(lastSize.cols, lastSize.rows);
    this.spawn();
  }

  private async spawn() {
    const ch = new Channel<ArrayBuffer | number[] | string>();
    const hush = this.opts.shell.kind === "wsl" ? new SudoHintFilter((s) => this.term.write(s)) : null;
    this.hush = hush;
    ch.onmessage = (msg) => {
      const data = typeof msg === "string" || msg instanceof ArrayBuffer ? msg : Uint8Array.from(msg);
      if (hush) hush.push(data);
      else this.term.write(typeof data === "string" ? data : new Uint8Array(data));
    };
    try {
      const cols = this.term.cols;
      const rows = this.term.rows;
      this.ptyId = await invoke<number>("pty_spawn", {
        args: {
          cwd: this.cwd,
          cols,
          rows,
          configDir: this.opts.configDir,
          shell: this.opts.shell,
          session: this.opts.session ?? null,
          pane: this.opts.pane,
        },
        onData: ch,
      });
      this.ptySize = `${cols}x${rows}`;
      byPty.set(this.ptyId, this);
      if (this.pending) {
        this.send(this.pending);
        this.pending = "";
      }
      this.fitNow();
    } catch (err) {
      this.term.write(`\r\n\x1b[31m${err}\x1b[0m\r\n`);
    }
  }

  send(data: string) {
    if (this.exited) return;
    if (this.ptyId == null) {
      this.pending += data;
      return;
    }
    invoke("pty_write", { id: this.ptyId, data }).catch(() => {});
  }

  private fitQueued = false;
  scheduleFit() {
    if (this.fitQueued) return;
    this.fitQueued = true;
    requestAnimationFrame(() => {
      this.fitQueued = false;
      this.fitNow();
    });
  }

  private fitNow() {
    this.snapCells();
    if (!this.opened || this.el.offsetWidth === 0 || this.el.offsetHeight === 0) return;
    this.fit.fit();
    lastSize = { cols: this.term.cols, rows: this.term.rows };
    this.syncPtySize();
  }

  private syncPtySize() {
    const size = `${this.term.cols}x${this.term.rows}`;
    if (this.ptyId == null || size === this.ptySize) return;
    this.ptySize = size;
    invoke("pty_resize", { id: this.ptyId, cols: this.term.cols, rows: this.term.rows }).catch(() => {});
  }

  focus() {
    this.term.focus();
  }

  clearAttention() {
    if (!this.attention) return;
    this.attention = false;
    this.opts.onChange();
  }

  setFontSize(px: number) {
    this.term.options.fontSize = px;
    this.snapCells();
    this.scheduleFit();
  }

  snapCells() {
    const ls = cellRounding(this.term.options.fontSize ?? 14);
    if (this.term.options.letterSpacing !== ls) this.term.options.letterSpacing = ls;
  }

  copySelection() {
    if (!this.term.hasSelection()) return;
    writeText(this.term.getSelection());
    this.term.clearSelection();
  }

  dropPaths(paths: string[]) {
    const kind = this.opts.shell.kind;
    const text = paths.map((p) => quotePath(shellPath(p, kind), kind)).join(" ");
    if (text) this.term.paste(text + " ");
    this.focus();
  }

  async paste() {
    const text = await readText().catch(() => "");
    if (text) this.term.paste(text);
    else {
      this.typed("\x16");
      this.send("\x16");
    }
  }

  private handleKey(e: KeyboardEvent): boolean {
    if (this.opts.isAppShortcut(e)) return false;
    const ctrl = e.ctrlKey && !e.altKey && !e.metaKey;
    const key = e.key.toLowerCase();
    if (ctrl && key === "c" && (e.shiftKey || this.term.hasSelection())) {
      if (e.type === "keydown" && this.term.hasSelection()) {
        writeText(this.term.getSelection());
        this.term.clearSelection();
      }
      return false;
    }
    if (ctrl && key === "v") {
      if (e.type === "keydown") {
        e.preventDefault();
        this.paste();
      }
      return false;
    }
    if (e.key === "Enter" && e.shiftKey && !e.ctrlKey && !e.altKey) {
      if (e.type === "keydown") {
        this.typed("\x1b\r");
        this.send("\x1b\r");
      }
      return false;
    }
    return true;
  }

  handleExit() {
    this.exited = true;
    if (this.ptyId != null) byPty.delete(this.ptyId);
    this.opts.onExit();
  }

  dispose() {
    if (this.ptyId != null && !this.exited) {
      byPty.delete(this.ptyId);
      invoke("pty_kill", { id: this.ptyId }).catch(() => {});
    }
    this.exited = true;
    this.hush?.cancel();
    this.term.dispose();
    this.el.remove();
  }
}
