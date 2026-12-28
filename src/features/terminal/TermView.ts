import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { call } from "../../infra/host";

const QUERY_REPLY = /^\x1b\[([?>=]?[\d;]*[Rc]|0n)$/;
const REPORT = /^\x1b(\[([IO]|<[\d;]+[Mm]|\??[\d;]*\$y)|\][\s\S]*(\x07|\x1b\\)|P[\s\S]*\x1b\\)$/;

const COLORS = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/** The terminal colours of the design tokens, as xterm wants them. */
function theme(): Record<string, string> {
  const probe = document.body.appendChild(document.createElement("i"));
  const color = (token: string) => {
    probe.style.color = `var(--term-${token})`;
    return getComputedStyle(probe).color;
  };
  const out: Record<string, string> = {
    background: color("background"),
    foreground: color("foreground"),
    cursor: color("cursor"),
    cursorAccent: color("background"),
    selectionBackground: color("selection"),
  };
  for (const name of COLORS) {
    out[name] = color(name);
    out[`bright${name[0].toUpperCase()}${name.slice(1)}`] = color(`bright-${name}`);
  }
  probe.remove();
  return out;
}

export interface TermOptions {
  tab: string;
  windows: boolean;
  /** Whether the terminal itself runs on Windows. */
  conpty: boolean;
  /** The size the terminal has now, as far as the window knows. */
  currentSize: () => [number, number] | null;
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
  private disposed = false;
  /** The size the host last reported, as `cols x rows`. */
  private hostSize = "";
  /** The size that fitted into the pane at the last look. */
  private paneSize = "";
  private fitQueued = false;
  private gl: WebglAddon | null = null;
  private linkTarget: HTMLDivElement | null = null;

  constructor(private opts: TermOptions) {
    this.el = document.createElement("div");
    this.el.className = "pane term";
    this.el.dataset.tab = opts.tab;
    this.term = new Terminal({
      fontFamily: FONT,
      fontSize: opts.fontSize,
      lineHeight: 1.2,
      cursorBlink: true,
      cursorStyle: "bar",
      allowProposedApi: true,
      scrollback: 20000,
      theme: theme(),
      linkHandler: {
        activate: (e, uri) => this.openLink(e, new URL(uri).href),
        hover: (e, uri) => this.showTarget(e, uri),
        leave: () => this.hideTarget(),
      },
      windowsPty: opts.conpty ? { backend: "conpty", buildNumber: 26100 } : undefined,
    });
    this.term.loadAddon(this.fit);
    this.term.loadAddon(new WebLinksAddon((e, uri) => this.openLink(e, uri)));
    this.term.onData((d) => {
      if (!QUERY_REPLY.test(d)) this.send(d, !REPORT.test(d));
    });
    this.term.attachCustomKeyEventHandler((e) => this.handleKey(e));
    this.el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      this.opts.onContextMenu(this);
    });
    this.el.addEventListener("focusin", () => {
      this.opts.onFocus();
      this.fitNow(true, true);
    });
    this.el.addEventListener("mousedown", () => this.fitNow(true, true));
    new ResizeObserver(() => this.scheduleFit()).observe(this.el);
    new IntersectionObserver((seen) => this.accelerate(seen[seen.length - 1].isIntersecting)).observe(this.el);
    live.add(this);
  }

  get tab(): string {
    return this.opts.tab;
  }

  private openLink(e: MouseEvent, uri: string) {
    this.hideTarget();
    if (e.ctrlKey || e.metaKey) openUrl(uri);
    else this.opts.onLink(uri);
  }

  /** Shows where a link with its own text leads, beside the pointer and inside the terminal. */
  private showTarget(e: MouseEvent, uri: string) {
    const host = this.term.element;
    if (!host) return;
    this.hideTarget();
    const tip = host.appendChild(document.createElement("div"));
    tip.className = "xterm-hover link-target line-clamp-4 rounded-sm border border-line-strong bg-overlay px-2 py-1 text-sm break-all text-ink shadow-overlay";
    tip.textContent = new URL(uri).href;
    const box = host.getBoundingClientRect();
    const above = e.clientY - box.top - tip.offsetHeight - 14;
    tip.style.left = `${Math.max(0, Math.min(e.clientX - box.left, box.width - tip.offsetWidth))}px`;
    tip.style.top = `${above >= 0 ? above : e.clientY - box.top + 18}px`;
    this.linkTarget = tip;
  }

  private hideTarget() {
    this.linkTarget?.remove();
    this.linkTarget = null;
  }

  write(data: Uint8Array) {
    if (!this.disposed) this.term.write(data);
  }

  send(data: string, user = true) {
    if (this.disposed) return;
    if (user && this.opened) this.fitNow(true);
    call("term.input", { tab: this.tab, data, user }).catch(() => {});
  }

  mount() {
    if (this.opened) return this.scheduleFit();
    if (!this.el.isConnected || !this.el.offsetWidth) return;
    this.opened = true;
    const body = document.createElement("div");
    body.className = "term-body";
    this.el.appendChild(body);
    this.term.open(body);
    this.accelerate(true);
    const known = this.opts.currentSize();
    if (known) this.follow(...known);
    this.fitNow();
    this.attach();
  }

  /** A browser allows only about 16 WebGL contexts, so only terminals on screen hold one. */
  private accelerate(shown: boolean) {
    if (!this.opened || this.disposed) return;
    if (shown === !!this.gl) return;
    if (!shown) return this.release();
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => this.release());
      this.term.loadAddon(gl);
      this.gl = gl;
    } catch {}
  }

  private release() {
    const gl = this.gl;
    if (!gl) return;
    this.gl = null;
    const canvases = Array.from(this.el.querySelectorAll("canvas"));
    gl.dispose();
    for (const canvas of canvases) canvas.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
  }

  private async attach() {
    try {
      await call("term.attach", { tab: this.tab });
      this.fitNow();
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

  /** Takes the size the host reports, after the output that came before. */
  follow(cols: number, rows: number) {
    this.hostSize = `${cols}x${rows}`;
    this.term.write("", () => {
      if (!this.disposed && (cols !== this.term.cols || rows !== this.term.rows)) this.term.resize(cols, rows);
    });
  }

  /** Asks for the size of this pane; `claim` when the user works here, by default when they resized it. */
  private fitNow(claim?: boolean, unchanged = false) {
    if (this.disposed || !this.opened) return;
    this.snapCells();
    if (!this.el.offsetWidth || !this.el.offsetHeight) return;
    const fits = this.fit.proposeDimensions();
    if (!fits || !fits.cols || !fits.rows) return;
    const size = `${fits.cols}x${fits.rows}`;
    claim ??= size !== this.paneSize && document.hasFocus();
    this.paneSize = size;
    if (size === this.hostSize && !unchanged) return;
    call("term.resize", { tab: this.tab, cols: fits.cols, rows: fits.rows, claim }).catch(() => {});
  }

  focus() {
    this.term.focus();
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
    this.release();
    if (this.opened) call("term.detach", { tab: this.tab }).catch(() => {});
    this.term.dispose();
    this.el.remove();
  }
}
