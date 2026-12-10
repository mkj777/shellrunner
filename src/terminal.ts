import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { icons } from "./icons";

/** Input xterm generates by itself: focus reports, cursor position and device attribute replies, OSC/DCS answers */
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

/** Shell for pty_spawn */
export type ShellSpec = { kind: "wsl"; distro: string } | { kind: "gitbash" } | { kind: "pwsh" } | { kind: "powershell" } | { kind: "cmd" };

export interface TermOptions {
  cwd: string;
  /** WSL: tmux session to attach to or create; the shell then survives app restarts */
  session?: string;
  /** Id on the agent bus (SHELLRUNNER_PANE), so agents can message and hand over this pane */
  pane: string;
  configDir: string | null;
  shell: ShellSpec;
  fontSize: number;
  isAppShortcut: (e: KeyboardEvent) => boolean;
  onChange: () => void;
  /** done: Claude finished; input: Claude (or another program) signals via bell/OSC */
  onNotify: (kind: "done" | "input", title: string | null, body: string | null) => void;
  onExit: () => void;
  onFocus: () => void;
  onLink: (uri: string, e: MouseEvent) => void;
  onContextMenu: (view: TermView) => void;
}

const SPINNER = /^[⠀-⣿✳✻✽✶✢·*•◐◓◑◒]+\s*/u;

const SUDO_MARK = 'To run a command as administrator (user "root")';
/** The notice plus the blank line after it. ConPTY writes the trailing line breaks as a cursor jump (ESC[<row>;1H). */
const SUDO_HINT =
  /To run a command as administrator \(user "root"\), use "sudo <command>"\.\r?\nSee "man sudo_root" for details\.(?:\r?\n(?:\r?\n)?|\x1b\[(\d+);1H)/;
/** The notice takes three rows (two of text, one blank) */
const SUDO_ROWS = 3;
/** The notice with its line breaks is at most ~115 characters; more without a match means it is something else */
const SUDO_MAX = 128;

/**
 * Hides the notice Ubuntu's /etc/bash.bashrc prints when a shell starts
 * ("To run a command as administrator …"). Only filters the first seconds of a
 * WSL shell and holds back at most the part that could be the start of the notice.
 * Afterwards it only decodes, so a character split across chunks stays intact.
 */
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
      // Move the cursor jump up by the removed rows
      const row = m[1] ? Number(m[1]) - SUDO_ROWS : 0;
      const jump = row > 1 ? `\x1b[${row};1H` : m[1] ? "\x1b[1;1H" : "";
      this.buf = this.buf.slice(0, m.index) + jump + this.buf.slice(m.index + m[0].length);
      this.finish();
      return;
    }
    // Hold back from the start of the notice (or a possible start at the end)
    let hold = this.buf.indexOf(SUDO_MARK);
    if (hold >= 0 && this.buf.length - hold > SUDO_MAX) {
      // Starts like the notice but does not match (e.g. split by escape sequences): stop holding back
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

  /** Terminal closed: drop what is held back and stop the timer */
  cancel() {
    this.active = false;
    clearTimeout(this.timer);
    this.buf = "";
  }

  private finish() {
    if (!this.active) return;
    this.active = false;
    clearTimeout(this.timer);
    // The decoder may still hold the start of a character; later chunks go through it too
    const rest = this.buf;
    this.buf = "";
    if (rest) this.write(rest);
  }
}

const FONT = '"Cascadia Mono", "JetBrains Mono", Consolas, monospace';
let measureCtx: CanvasRenderingContext2D | null = null;

/**
 * xterm rounds the cell width down to whole device pixels. At 125 % scaling a 13 px
 * Cascadia Mono glyph is 9.52 px wide but gets a 9 px cell, so letters crowd together.
 * Returns the letterSpacing (in device pixels) that rounds to the nearest pixel instead.
 */
function cellRounding(fontSize: number): number {
  measureCtx ??= document.createElement("canvas").getContext("2d");
  if (!measureCtx) return 0;
  measureCtx.font = `${fontSize}px ${FONT}`;
  const w = measureCtx.measureText("W").width * window.devicePixelRatio;
  return w - Math.floor(w) >= 0.5 ? 1 : 0;
}

const byPty = new Map<number, TermView>();
listen<{ id: number }>("pty-exit", (e) => byPty.get(e.payload.id)?.handleExit());

// Cell metrics change without the pane resizing when the font finishes loading or the window
// moves to a screen with another scale: refit, or xterm and the PTY end up with different sizes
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

/** Size of the last pane that could be measured: hidden panes start their shell with it */
let lastSize = { cols: 80, rows: 24 };

let uid = 0;

/** C:\a\b → /mnt/c/a/b (WSL) or /c/a/b (Git Bash); \\wsl.localhost\<distro>\x → /x in WSL */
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
  /** cols x rows the PTY has right now (spawned with or last resized to) */
  private ptySize = "";
  private opened = false;
  private exited = false;
  private pending = "";
  private hush: SudoHintFilter | null = null;
  private rawTitle = "";
  /** Current directory, reported via OSC 9;9 / OSC 7 */
  cwd: string;
  /** Claude is working (spinner in the window title) */
  busy = false;
  /** Claude Code runs in this terminal (✳ in the title) */
  isClaude = false;
  /** Waiting for the user: done or needs an answer. Cleared on focus or typing. */
  attention = false;
  /**
   * Messages from other agents that Claude in this pane has not read yet. Claude gets them through
   * its hooks (next prompt or end of its turn); until then they show at the top right of the pane.
   */
  private messages: { from: string; text: string; hint: string }[] = [];
  private msgEl: HTMLElement | null = null;
  /** When the user last typed here */
  private lastInputAt = 0;
  /** The user typed something that was not sent yet (no Enter or Ctrl+C after it) */
  private draft = false;
  /** Lines waiting until the user stops typing; checked again right before typing */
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
      // Claude Code shows a braille spinner in the title while it works
      this.busy = /^[⠀-⣿]/u.test(t);
      this.opts.onChange();
      if (wasBusy && !this.busy) this.opts.onNotify("done", null, null);
    });
    this.term.onBell(() => this.opts.onNotify("input", null, null));
    this.term.onData((d) => {
      // Replies xterm sends by itself (focus reports, cursor position, device attributes, OSC
      // answers) are no typing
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
      // WSL reports Linux paths (/home/max/project) and keeps them.
      // Git Bash reports /c/Users/…, which becomes a Windows path again.
      // PROMPT_COMMAND sends $PWD unencoded: no new URL, or # and ? would become fragment/query,
      // and a % would make decodeURIComponent throw.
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

  /** Title without spinner, or empty if it only holds the shell's path */
  get title(): string {
    const t = this.rawTitle.replace(SPINNER, "").trim();
    // Shell titles are not names: path of an .exe (PowerShell), Windows path, "user@host: path" (bash),
    // MINGW64:/c/… (Git Bash)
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

  /** Id on the agent bus */
  get pane(): string {
    return this.opts.pane;
  }

  showMessage(from: string, text: string, hint: string) {
    this.messages.push({ from, text, hint });
    this.renderMessages();
  }

  /** Something the user typed (also keys sent around xterm: image paste, Shift+Enter) */
  private typed(d: string) {
    this.lastInputAt = Date.now();
    // Enter sends the input, Ctrl+C clears it; anything else leaves text in it. Text typed in
    // one go (a paste, a test) counts by its last key.
    this.draft = !/[\r\x03]$/.test(d);
  }

  /** There may be unsent text in the input, which a typed line would send along */
  get hasDraft(): boolean {
    return this.draft;
  }

  /**
   * Nothing unsent in the input, and the user typed nothing here since `since` (ms; when Claude
   * became idle, from its hooks)
   */
  canWake(since: number): boolean {
    return !this.draft && this.lastInputAt < since;
  }

  /**
   * Types a line and presses Enter (separately, or Claude Code takes it as a paste with a line
   * break). Waits while the user typed in the last 15 seconds or has a draft. Right before
   * typing, `valid` is asked again (is the receiver still the same waiting agent?); with
   * `dropIfTyped` the line is dropped once the user typed after it was queued.
   */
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
    // The user may have typed while we asked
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

  /** The last `lines` lines up to the cursor, as text */
  screenText(lines = 30): string {
    const b = this.term.buffer.active;
    const end = b.baseY + b.cursorY;
    const out: string[] = [];
    for (let i = Math.max(0, end - lines + 1); i <= end; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
    return out.join("\n");
  }

  /**
   * After a takeover to another Claude account: Claude Code asks whether to copy a session that
   * belongs to another account ("This session belongs to another account", then "Copy this
   * session to …?"). Answers both with copy and continue, choosing by what is highlighted. Ends
   * when Claude works on the resume prompt, or `timeout` ms passed (20 s without any dialog).
   */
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

  /** Claude read them (its hook took them from the inbox) */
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
        // Only hides it here: Claude still gets it with its next prompt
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

  /** tmux session behind this terminal, if it survives restarts */
  get session(): string | undefined {
    return this.opts.session;
  }

  get exitedAlready() {
    return this.exited;
  }

  /** Called once the element is in the DOM */
  mount() {
    if (this.opened) {
      this.scheduleFit();
      return;
    }
    this.opened = true;
    // xterm's fit measures its parent including padding, so the padding sits on .term and
    // xterm gets an inner box of exactly the space it may use
    const body = document.createElement("div");
    body.className = "term-body";
    this.el.appendChild(body);
    this.term.open(body);
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose());
      this.term.loadAddon(gl);
    } catch {
      /* DOM renderer as fallback */
    }
    this.fitNow();
    // A pane in a hidden tab cannot be measured; 80x24 would shrink a running Claude session
    if (this.el.offsetWidth === 0) this.term.resize(lastSize.cols, lastSize.rows);
    this.spawn();
  }

  private async spawn() {
    const ch = new Channel<ArrayBuffer | number[] | string>();
    const hush = this.opts.shell.kind === "wsl" ? new SudoHintFilter((s) => this.term.write(s)) : null;
    this.hush = hush;
    ch.onmessage = (msg) => {
      const data = typeof msg === "string" || msg instanceof ArrayBuffer ? msg : Uint8Array.from(msg);
      // WSL: always through the filter; after its first seconds it only decodes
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

  /** Tell the PTY whenever its size differs from xterm's, also for fits done while it was still starting */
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

  /** Round the cell width to the nearest device pixel (see cellRounding) */
  snapCells() {
    const ls = cellRounding(this.term.options.fontSize ?? 14);
    if (this.term.options.letterSpacing !== ls) this.term.options.letterSpacing = ls;
  }

  copySelection() {
    if (!this.term.hasSelection()) return;
    writeText(this.term.getSelection());
    this.term.clearSelection();
  }

  /** Files dropped from Explorer: paste their paths the way this shell spells them, quoted */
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
      // No text: pass Ctrl+V through (e.g. an image for Claude)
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
    // Shift+Enter = new line in Claude Code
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
