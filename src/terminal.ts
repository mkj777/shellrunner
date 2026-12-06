import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";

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

/** Shell für pty_spawn: WSL2 mit bash, sonst Git Bash, sonst PowerShell */
export type ShellSpec = { kind: "wsl"; distro: string } | { kind: "gitbash" } | { kind: "powershell" };

export interface TermOptions {
  cwd: string;
  configDir: string | null;
  shell: ShellSpec;
  fontSize: number;
  isAppShortcut: (e: KeyboardEvent) => boolean;
  onChange: () => void;
  /** done: Claude ist fertig geworden; input: Claude (oder ein anderes Programm) meldet sich per Bell/OSC */
  onNotify: (kind: "done" | "input", title: string | null, body: string | null) => void;
  onExit: () => void;
  onFocus: () => void;
  onLink: (uri: string, e: MouseEvent) => void;
  onContextMenu: (view: TermView) => void;
}

const SPINNER = /^[⠀-⣿✳✻✽✶✢·*•◐◓◑◒]+\s*/u;

const SUDO_MARK = 'To run a command as administrator (user "root")';
/** Der Hinweis samt Leerzeile danach. ConPTY schreibt die Zeilenumbrüche am Ende als Cursor-Sprung (ESC[<Zeile>;1H). */
const SUDO_HINT =
  /To run a command as administrator \(user "root"\), use "sudo <command>"\.\r?\nSee "man sudo_root" for details\.(?:\r?\n(?:\r?\n)?|\x1b\[(\d+);1H)/;
/** Der Hinweis belegt drei Zeilen (zwei Text, eine leer) */
const SUDO_ROWS = 3;

/**
 * Blendet den Hinweis aus, den Ubuntus /etc/bash.bashrc beim Start jeder Shell zeigt
 * ("To run a command as administrator …"). Filtert nur die ersten Sekunden einer
 * WSL-Shell und hält dabei höchstens den Teil zurück, der der Anfang des Hinweises sein kann.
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
    this.buf += typeof data === "string" ? data : this.decoder.decode(data, { stream: true });
    const m = SUDO_HINT.exec(this.buf);
    if (m) {
      // Cursor-Sprung um die entfernten Zeilen nach oben verschieben
      const row = m[1] ? Number(m[1]) - SUDO_ROWS : 0;
      const jump = row > 1 ? `\x1b[${row};1H` : m[1] ? "\x1b[1;1H" : "";
      this.buf = this.buf.slice(0, m.index) + jump + this.buf.slice(m.index + m[0].length);
      this.finish();
      return;
    }
    // Ab dem Anfang des Hinweises (oder einem möglichen Anfang am Ende) zurückhalten
    let hold = this.buf.indexOf(SUDO_MARK);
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

  private finish() {
    if (!this.active) return;
    this.active = false;
    clearTimeout(this.timer);
    const rest = this.buf + this.decoder.decode();
    this.buf = "";
    if (rest) this.write(rest);
  }
}

const byPty = new Map<number, TermView>();
listen<{ id: number }>("pty-exit", (e) => byPty.get(e.payload.id)?.handleExit());

let uid = 0;

export class TermView {
  readonly kind = "term" as const;
  readonly uid = ++uid;
  readonly el: HTMLDivElement;
  readonly term: Terminal;
  private fit = new FitAddon();
  private ptyId: number | null = null;
  private opened = false;
  private exited = false;
  private pending = "";
  private rawTitle = "";
  /** Aktuelles Verzeichnis, gemeldet per OSC 9;9 / OSC 7 */
  cwd: string;
  /** Claude arbeitet gerade (Spinner im Fenstertitel) */
  busy = false;
  /** Claude Code läuft in diesem Terminal (✳ im Titel) */
  isClaude = false;
  /** Wartet auf den Nutzer: fertig oder braucht eine Antwort. Wird beim Hinsehen/Tippen gelöscht. */
  attention = false;

  constructor(private opts: TermOptions) {
    this.cwd = opts.cwd;
    this.el = document.createElement("div");
    this.el.className = "pane term";
    this.term = new Terminal({
      fontFamily: '"Cascadia Mono", "JetBrains Mono", Consolas, monospace',
      fontSize: opts.fontSize,
      lineHeight: 1.22,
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
      // Claude Code zeigt im Titel einen Braille-Spinner, solange es arbeitet
      this.busy = /^[⠀-⣿]/u.test(t);
      this.opts.onChange();
      if (wasBusy && !this.busy) this.opts.onNotify("done", null, null);
    });
    this.term.onBell(() => this.opts.onNotify("input", null, null));
    this.term.onData((d) => {
      this.clearAttention();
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
      // WSL meldet Linux-Pfade (/home/max/projekt) und bleibt dabei.
      // Git Bash meldet /c/Users/…, das wird wieder ein Windows-Pfad.
      // PROMPT_COMMAND schickt $PWD unkodiert: kein new URL, sonst würden # und ? zu Fragment/Query
      // und ein % ließe decodeURIComponent scheitern.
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

  /** Titel ohne Spinner, oder leer wenn nur der Pfad der Shell drinsteht */
  get title(): string {
    const t = this.rawTitle.replace(SPINNER, "").trim();
    // Shell-Titel sind kein Name: Pfad einer .exe (PowerShell), Windows-Pfad, „user@host: pfad“ (bash),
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

  get exitedAlready() {
    return this.exited;
  }

  /** Wird aufgerufen, sobald das Element im DOM hängt */
  mount() {
    if (this.opened) {
      this.scheduleFit();
      return;
    }
    this.opened = true;
    this.term.open(this.el);
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose());
      this.term.loadAddon(gl);
    } catch {
      /* DOM-Renderer als Rückfall */
    }
    this.fitNow();
    this.spawn();
  }

  private async spawn() {
    const ch = new Channel<ArrayBuffer | number[] | string>();
    const hush = this.opts.shell.kind === "wsl" ? new SudoHintFilter((s) => this.term.write(s)) : null;
    ch.onmessage = (msg) => {
      const data = typeof msg === "string" || msg instanceof ArrayBuffer ? msg : Uint8Array.from(msg);
      if (hush?.active) hush.push(data);
      else this.term.write(typeof data === "string" ? data : new Uint8Array(data));
    };
    try {
      this.ptyId = await invoke<number>("pty_spawn", {
        args: {
          cwd: this.cwd,
          cols: this.term.cols,
          rows: this.term.rows,
          configDir: this.opts.configDir,
          shell: this.opts.shell,
        },
        onData: ch,
      });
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
    if (!this.opened || this.el.offsetWidth === 0 || this.el.offsetHeight === 0) return;
    const before = `${this.term.cols}x${this.term.rows}`;
    this.fit.fit();
    if (this.ptyId != null && before !== `${this.term.cols}x${this.term.rows}`) {
      invoke("pty_resize", { id: this.ptyId, cols: this.term.cols, rows: this.term.rows }).catch(() => {});
    }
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
    this.scheduleFit();
  }

  copySelection() {
    if (!this.term.hasSelection()) return;
    writeText(this.term.getSelection());
    this.term.clearSelection();
  }

  async paste() {
    const text = await readText().catch(() => "");
    if (text) this.term.paste(text);
    else this.send("\x16"); // kein Text: Ctrl+V durchreichen (z. B. Bild für Claude)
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
    // Shift+Enter = Zeilenumbruch in Claude Code
    if (e.key === "Enter" && e.shiftKey && !e.ctrlKey && !e.altKey) {
      if (e.type === "keydown") this.send("\x1b\r");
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
    this.term.dispose();
    this.el.remove();
  }
}
