import { chromium, expect, type Browser, type Page } from "@playwright/test";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { connect, type Socket } from "node:net";
import { constants, setPriority, tmpdir } from "node:os";
import { basename, delimiter, dirname, join, resolve } from "node:path";

export const EXE = resolve("src-tauri/target/debug/shellrunner.exe");
const PORT = 9333;
const PEER = "127.0.0.1:47931";
const HOME = "127.0.0.1:47932";

/** What the browser processes of the window were started with. */
function diagnosis(): string {
  const script =
    "$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'); \"elevated: $admin\"; " +
    "Get-CimInstance Win32_Process -Filter \"name='msedgewebview2.exe'\" | Where-Object CommandLine -notmatch '--type=' | ForEach-Object CommandLine; " +
    "netstat -ano | Select-String LISTENING | Select-String ':9333|:1430'";
  try {
    return execFileSync("powershell", ["-NoProfile", "-Command", script]).toString();
  } catch (e) {
    return String(e);
  }
}

/** A connection to a session host or a terminal keeper. */
export class Line {
  closed = false;
  private next = 0;
  private waiting = new Map<number, (v: any) => void>();

  private constructor(private socket: Socket) {
    let buffered = Buffer.alloc(0);
    socket.on("error", () => {});
    socket.on("close", () => (this.closed = true));
    socket.on("data", (data) => {
      buffered = Buffer.concat([buffered, data]);
      while (buffered.length >= 4 && buffered.length >= 4 + buffered.readUInt32LE(0)) {
        const body = buffered.subarray(4, 4 + buffered.readUInt32LE(0));
        buffered = buffered.subarray(4 + body.length);
        if (body[0] !== 0) continue;
        const message = JSON.parse(body.subarray(1).toString());
        this.waiting.get(message.id)?.(message);
      }
    });
  }

  static async open(endpoint: string): Promise<Line> {
    let line: Line | undefined;
    const once = () =>
      new Promise<boolean>((ok) => {
        const socket = connect(endpoint);
        socket.once("connect", () => {
          line = new Line(socket);
          ok(true);
        });
        socket.once("error", () => ok(false));
      });
    await expect.poll(once, { timeout: 20_000 }).toBe(true);
    return line!;
  }

  private write(body: Buffer) {
    const length = Buffer.alloc(4);
    length.writeUInt32LE(body.length);
    this.socket.write(Buffer.concat([length, body]));
  }

  call<T = any>(method: string, params: object = {}): Promise<T> {
    const id = ++this.next;
    return new Promise<T>((ok, fail) => {
      this.waiting.set(id, (m) => (m.error === undefined ? ok(m.ok) : fail(new Error(m.error))));
      this.write(Buffer.concat([Buffer.from([0]), Buffer.from(JSON.stringify({ id, method, params }))]));
    });
  }

  /** Types into a terminal of a keeper. */
  type(tab: string, text: string) {
    this.write(Buffer.concat([Buffer.from([1, tab.length]), Buffer.from(tab + text)]));
  }

  close() {
    this.socket.destroy();
  }
}

/** A running dev build with its own data folder, home folder and fake accounts. */
export class App {
  root = mkdtempSync(join(tmpdir(), "sr-e2e-"));
  home = join(this.root, "home");
  work = join(this.root, "work");
  page!: Page;
  /** The program the window is started from. */
  exe = EXE;
  /** What the window and all it starts find in their environment besides the usual. */
  extra: Record<string, string> = {};
  /** Without accounts a released program, which knows no test servers, asks nobody for limits. */
  accounts = true;
  private bin = join(this.root, "bin");
  private process: ChildProcess | null = null;
  private browser: Browser | null = null;
  private socket: string | undefined;
  private server: Server | null = null;
  private limits = "";

  async setup(before?: (state: string) => void | Promise<void>) {
    for (const dir of [this.home, this.work, this.bin, join(this.root, "data")]) mkdirSync(dir, { recursive: true });
    for (const id of this.accounts ? [".claude", ".claude2"] : []) {
      const dir = join(this.home, id);
      mkdirSync(dir);
      writeFileSync(join(dir, ".credentials.json"), JSON.stringify({ claudeAiOauth: { accessToken: "test", expiresAt: 9999999999999, subscriptionType: "max" } }));
      writeFileSync(join(dir, ".claude.json"), "{}");
    }
    writeFileSync(join(this.bin, "claude.ps1"), 'Write-Host "FAKE CLAUDE in $env:CLAUDE_CONFIG_DIR"\n');
    writeFileSync(join(this.bin, "claude.cmd"), "@echo the real claude must never run in tests\r\n");
    mkdirSync(join(this.home, ".codex"));
    if (this.accounts) writeFileSync(join(this.home, ".codex", "auth.json"), JSON.stringify({ tokens: { access_token: "test", account_id: "test" } }));
    writeFileSync(join(this.bin, "codex.ps1"), 'Write-Host "FAKE CODEX $args in $env:CODEX_HOME"\n');
    writeFileSync(join(this.bin, "codex.cmd"), "@echo the real codex must never run in tests\r\n");
    writeFileSync(join(this.bin, "gh.cmd"), "@echo the real gh must never run in tests 1>&2\r\n@exit /b 1\r\n");
    const claude = { five_hour: { utilization: 41, resets_at: "2099-01-01T00:00:00Z" }, seven_day: { utilization: 0, resets_at: "2099-01-05T00:00:00Z" } };
    const codex = {
      rate_limit: {
        primary_window: { used_percent: 17, limit_window_seconds: 18000, reset_at: 4070908800 },
        secondary_window: { used_percent: 3, limit_window_seconds: 604800, reset_at: 4071254400 },
      },
    };
    this.limits = await this.serve((url) =>
      url.startsWith("/page")
        ? ["text/html", `<title>Test page</title><h1>Hello from ${url}</h1>`]
        : ["application/json", JSON.stringify(url.startsWith("/codex") ? codex : claude)],
    );
    const state = join(this.root, "data", "state-dev");
    mkdirSync(state, { recursive: true });
    await before?.(state);
    await this.open();
  }

  get url() {
    return this.limits;
  }

  private serve(answer: (url: string) => [string, string]): Promise<string> {
    this.server = createServer((req, res) => {
      const [type, body] = answer(req.url ?? "/");
      res.writeHead(200, { "content-type": type });
      res.end(body);
    });
    return new Promise((ok) => this.server!.listen(0, "127.0.0.1", () => ok(`http://127.0.0.1:${(this.server!.address() as { port: number }).port}`)));
  }

  /** The environment that keeps a run apart from the user's own shellrunner. */
  environment(): NodeJS.ProcessEnv {
    const env: NodeJS.ProcessEnv = { ...process.env };
    for (const key of ["SHELLRUNNER_PANE", "SHELLRUNNER_BUS", "CLAUDE_CONFIG_DIR", "CODEX_HOME"]) delete env[key];
    const path = Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
    env[path] = `${this.bin}${delimiter}${env[path]}`;
    Object.assign(env, {
      SHELLRUNNER_DATA: join(this.root, "data"),
      SHELLRUNNER_HOME: this.home,
      SHELLRUNNER_GH: join(this.bin, "gh.cmd"),
      SHELLRUNNER_NO_PROFILE: "1",
      SHELLRUNNER_OWNER: String(process.pid),
      NO_COLOR: "1",
      SHELLRUNNER_REMOTE_BIND: HOME,
      SHELLRUNNER_PEERS: PEER,
      SHELLRUNNER_USAGE_URL: `${this.limits}/usage`,
      SHELLRUNNER_CODEX_USAGE_URL: `${this.limits}/codex`,
      WEBVIEW2_USER_DATA_FOLDER: join(this.root, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
      ...this.extra,
    });
    return env;
  }

  /** Starts the window; the session host comes with it. */
  async open(args: string[] = []) {
    const env = this.environment();
    // The window inherits a lower priority, as when it is started from a terminal of shellrunner.
    setPriority(constants.priority.PRIORITY_BELOW_NORMAL);
    this.process = spawn(this.exe, args, { env, stdio: ["ignore", "pipe", "pipe"] });
    setPriority(constants.priority.PRIORITY_NORMAL);
    let output = "";
    for (const stream of [this.process.stdout, this.process.stderr]) stream!.on("data", (d) => (output += d));
    await expect
      .poll(() => this.debugPort(), { timeout: 30_000, message: "waiting for the debug port to open" })
      .toBe(true)
      .catch((e) => {
        throw new Error(`${e.message}\nexit code: ${this.process!.exitCode}\noutput: ${output}\n${diagnosis()}`);
      });
    await this.attach();
  }

  /** Waits until the window has started itself again, then uses the new one. */
  async restarted() {
    await expect.poll(() => this.page.isClosed() || !this.browser!.isConnected(), { timeout: 30_000, message: "waiting for the window to close" }).toBe(true);
    await this.browser!.close().catch(() => {});
    const old = this.socket;
    await expect.poll(async () => ((await this.browserSocket()) ?? old) !== old, { timeout: 30_000, message: "waiting for the new window to open" }).toBe(true);
    await this.attach();
  }

  private async attach() {
    this.socket = await this.browserSocket();
    this.browser = await chromium.connectOverCDP(this.socket!);
    await expect.poll(() => this.find() !== undefined, { timeout: 30_000, message: "waiting for the app page" }).toBe(true);
    this.page = this.find()!;
    await this.page
      .waitForFunction(() => !!(window as any).__shellrunnerTest?.state(), undefined, { timeout: 30_000 })
      .catch((e) => {
        throw new Error(`${e.message}\n${this.logs()}`);
      });
  }

  /** The address of the browser behind the debug port, which a new window process changes. */
  private async browserSocket(): Promise<string | undefined> {
    const answer = await fetch(`http://127.0.0.1:${PORT}/json/version`).catch(() => null);
    if (!answer?.ok) return undefined;
    return ((await answer.json().catch(() => ({}))) as { webSocketDebuggerUrl?: string }).webSocketDebuggerUrl;
  }

  private async debugPort(): Promise<boolean> {
    return (await this.browserSocket()) !== undefined;
  }

  /** The embedded browser showing this address. */
  web(url: string): Page {
    const page = this.browser!.contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url() === url);
    if (!page) throw new Error(`no browser shows ${url}`);
    return page;
  }

  private logFiles(names: string[]): string[] {
    const folders = readdirSync(join(this.root, "data")).filter((name) => name.startsWith("logs"));
    return folders.flatMap((folder) => names.map((name) => join(this.root, "data", folder, name))).filter(existsSync);
  }

  /** The end of what host and keeper noted, to explain a failure. */
  private logs(): string {
    return this.logFiles(["host.log", "keeper.log"]).map((file) => `${file}\n${readFileSync(file, "utf8").split("\n").slice(-25).join("\n")}`).join("\n");
  }

  /** Puts the logs where the CI picks them up when a test failed. */
  private keepLogs() {
    if (!process.env.CI) return;
    for (const file of this.logFiles(["host.1.log", "host.log", "keeper.1.log", "keeper.log"])) {
      const folder = resolve("test-results", "logs", basename(this.root), basename(dirname(file)));
      mkdirSync(folder, { recursive: true });
      copyFileSync(file, join(folder, basename(file)));
    }
  }

  private find(): Page | undefined {
    return this.browser!.contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url().includes("localhost:1430"));
  }

  /** The process id of the window. */
  get pid(): number {
    return this.process!.pid!;
  }

  /**
   * Drags each corner of the window 60 pixels inwards with the real mouse and returns how much
   * smaller the window became, as "width,height" per corner.
   */
  dragCorners(): Record<string, string> {
    const script = `
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class W {
  public struct R { public int l, t, r, b; }
  [DllImport("user32")] public static extern bool SetProcessDPIAware();
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
  [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
}
'@
[void][W]::SetProcessDPIAware()
$h = (Get-Process -Id ${this.process!.pid}).MainWindowHandle
$sizes = @{}
foreach ($corner in @('NorthWest', 1, 1), @('NorthEast', -1, 1), @('SouthEast', -1, -1), @('SouthWest', 1, -1)) {
  $name, $dx, $dy = $corner
  [void][W]::SetWindowPos($h, [IntPtr]::Zero, 20, 20, 900, 620, 0)
  [void][W]::SetForegroundWindow($h)
  Start-Sleep -Milliseconds 700
  $a = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$a)
  $x = if ($dx -gt 0) { $a.l + 6 } else { $a.r - 7 }
  $y = if ($dy -gt 0) { $a.t + 6 } else { $a.b - 7 }
  [void][W]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 300
  [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 500
  foreach ($i in 1..6) { [void][W]::SetCursorPos($x + $dx * 10 * $i, $y + $dy * 10 * $i); Start-Sleep -Milliseconds 50 }
  [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 500
  $b = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$b)
  $sizes[$name] = "$(($a.r - $a.l) - ($b.r - $b.l)),$(($a.b - $a.t) - ($b.b - $b.t))"
}
$sizes | ConvertTo-Json -Compress`;
    const encoded = Buffer.from(script, "utf16le").toString("base64");
    return JSON.parse(execFileSync("powershell", ["-NoProfile", "-EncodedCommand", encoded], { stdio: ["ignore", "pipe", "inherit"] }).toString());
  }

  /** Closes another window of the app as its close button does. */
  closeTitled(title: string) {
    const script = `
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class C {
  [DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(IntPtr c, string title);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
}
'@
$h = [C]::FindWindow([IntPtr]::Zero, '${title}')
if ($h -eq [IntPtr]::Zero) { exit 1 }
[void][C]::PostMessage($h, 16, [IntPtr]::Zero, [IntPtr]::Zero)`;
    execFileSync("powershell", ["-NoProfile", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")]);
  }

  /** Ends the window process, as closing or killing it would. */
  async closeWindow() {
    const ended = !this.process || this.process.exitCode !== null || this.process.signalCode !== null;
    const gone = ended ? Promise.resolve() : new Promise((ok) => this.process!.once("exit", ok));
    await this.browser?.close().catch(() => {});
    this.process?.kill();
    await gone;
    await expect.poll(() => this.debugPort(), { timeout: 30_000 }).toBe(false);
  }

  async shutdown() {
    this.keepLogs();
    await this.call("background.quit").catch(() => {});
    await this.closeWindow();
    this.server?.close();
  }

  call<T = any>(method: string, params: object = {}): Promise<T> {
    return this.page.evaluate(([m, p]) => (window as any).__shellrunnerTest.call(m, p), [method, params] as const);
  }

  state(): Promise<any> {
    return this.page.evaluate(() => (window as any).__shellrunnerTest.state());
  }

  focused(): Promise<string> {
    return this.page.evaluate(() => (window as any).__shellrunnerTest.focused());
  }

  screen(tab: string): Promise<string> {
    return this.page.evaluate((t) => (window as any).__shellrunnerTest.screen(t, 200), tab);
  }

  async expectScreen(tab: string, text: string) {
    await expect.poll(() => this.screen(tab), { timeout: 20_000, message: `waiting for ${tab} to show ${JSON.stringify(text)}` }).toContain(text);
  }

  /** Waits for a number to be printed and returns it. */
  async number(tab: string, pattern: RegExp): Promise<number> {
    await expect.poll(() => this.screen(tab), { timeout: 20_000, message: `waiting for ${tab} to show ${pattern}` }).toMatch(pattern);
    return Number((await this.screen(tab)).match(pattern)![1]);
  }

  /** Types into the focused terminal like the user would. */
  async type(line: string) {
    const tab = await this.focused();
    await expect(this.page.locator(`.term[data-tab="${tab}"] textarea`)).toBeFocused();
    await this.page.keyboard.type(line);
    await this.page.keyboard.press("Enter");
  }

  read(...parts: string[]): string {
    const file = join(this.home, ...parts);
    return existsSync(file) ? readFileSync(file, "utf8") : "";
  }
}

/** The session host of a second computer, without a window. */
export class Computer {
  root = mkdtempSync(join(tmpdir(), "sr-e2e-other-"));
  private process: ChildProcess | null = null;
  private line: Line | null = null;

  async start() {
    const env: NodeJS.ProcessEnv = { ...process.env };
    for (const key of ["SHELLRUNNER_PANE", "SHELLRUNNER_BUS", "CLAUDE_CONFIG_DIR", "CODEX_HOME"]) delete env[key];
    for (const dir of ["home", "data", "work"]) mkdirSync(join(this.root, dir), { recursive: true });
    Object.assign(env, {
      SHELLRUNNER_DATA: join(this.root, "data"),
      SHELLRUNNER_HOME: join(this.root, "home"),
      SHELLRUNNER_NO_PROFILE: "1",
      SHELLRUNNER_OWNER: String(process.pid),
      SHELLRUNNER_REMOTE_BIND: PEER,
      SHELLRUNNER_PEERS: HOME,
      SHELLRUNNER_USAGE_URL: "http://127.0.0.1:9/usage",
      SHELLRUNNER_TRUST_WINDOW: "1",
      SHELLRUNNER_SCREENS: "fake",
    });
    const endpoint = execFileSync(EXE, ["endpoint"], { env }).toString().trim();
    this.process = spawn(EXE, ["host"], { env, stdio: "ignore" });
    this.line = await Line.open(endpoint);
    await this.call("hello", { protocol: 3, client: "window" });
  }

  call<T = any>(method: string, params: object = {}): Promise<T> {
    return this.line!.call(method, params);
  }

  /** What its session host noted. */
  log(): string {
    const data = join(this.root, "data");
    const files = readdirSync(data).filter((name) => name.startsWith("logs"));
    return files
      .map((name) => join(data, name, "host.log"))
      .filter(existsSync)
      .map((file) => readFileSync(file, "utf8"))
      .join("\n");
  }

  async stop() {
    if (!this.process || this.process.exitCode !== null || this.process.signalCode) return;
    const gone = new Promise((ok) => this.process?.once("exit", ok));
    await this.call("background.quit").catch(() => {});
    this.line?.close();
    setTimeout(() => this.process?.kill(), 5_000);
    await gone;
  }
}
