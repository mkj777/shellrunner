// Renders the whole shellrunner window headless with a made-up host. See README.md.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, unlinkSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at < 0 ? undefined : args.splice(at, 2)[1];
};
const ref = option("--ref");
const dataFile = option("--data") ?? join(dirname(fileURLToPath(import.meta.url)), "data.mjs");
const only = option("--only")?.split(",");
const prefix = option("--prefix") ?? "";
const [width, height] = (option("--size") ?? "1440x900").split("x").map(Number);
const [tree, outDir] = args.map((p) => resolve(p));
if (!tree || !outDir) {
  console.error("node shot.mjs <worktree> <output folder> [--data file.mjs] [--only name,name] [--prefix text] [--ref origin/main] [--size 1440x900]");
  process.exit(2);
}
if (!existsSync(join(tree, "node_modules/vite"))) throw new Error(`run "pnpm install --frozen-lockfile" in ${tree} first`);
const need = createRequire(join(tree, "package.json"));
const load = (name) => import(pathToFileURL(need.resolve(name)).href);
const { chromium } = need("@playwright/test");
const { createServer } = await import(pathToFileURL(join(tree, "node_modules/vite/dist/node/index.js")).href);
const react = (await load("@vitejs/plugin-react")).default;
const tailwind = (await load("@tailwindcss/vite")).default;
const data = await import(pathToFileURL(resolve(dataFile)).href);

const temp = mkdtempSync(join(tmpdir(), "window-shot-"));
let root = tree;
let link;
if (ref) {
  root = join(temp, "tree");
  mkdirSync(root);
  const tar = join(temp, "tree.tar");
  execFileSync("git", ["-C", tree, "archive", "-o", tar, ref, "src", "index.html", "package.json", "tsconfig.json"]);
  const exe = process.platform === "win32" ? join(process.env.SystemRoot, "System32/tar.exe") : "tar";
  execFileSync(exe, ["-xf", tar, "-C", root]);
  link = join(root, "node_modules");
  symlinkSync(join(tree, "node_modules"), link, "junction");
}

/** Playwright's own headless browser, or the newest one that is installed. */
function browserPath() {
  if (existsSync(chromium.executablePath())) return undefined;
  const base = process.env.PLAYWRIGHT_BROWSERS_PATH ?? join(homedir(), process.platform === "win32" ? "AppData/Local/ms-playwright" : "Library/Caches/ms-playwright");
  const found = readdirSync(base).filter((d) => d.startsWith("chromium_headless_shell-")).sort((a, b) => Number(b.split("-")[1]) - Number(a.split("-")[1]));
  for (const dir of found)
    for (const sub of readdirSync(join(base, dir))) {
      const exe = join(base, dir, sub, process.platform === "win32" ? "chrome-headless-shell.exe" : "chrome-headless-shell");
      if (existsSync(exe)) return exe;
    }
  throw new Error("no headless Chromium: npx playwright install chromium-headless-shell");
}

/** Runs in the page before the app: answers what the app asks Tauri and the session host. */
function fakeTauri({ state, screens, answers }) {
  // Headless WebGL draws the terminal at twice its size; without it xterm draws with plain elements.
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    return kind.startsWith("webgl") ? null : getContext.call(this, kind, ...rest);
  };
  const callbacks = new Map();
  let next = 0;
  let frames;
  const sent = (window.__sent = []);
  const send = (message) => frames.onmessage(message);
  const output = (tab, text) => {
    const [name, body] = [tab, text].map((t) => new TextEncoder().encode(t));
    send([name.length, ...name, ...body]);
  };
  const host = {
    hello: () => ({ version: "0.0.0" }),
    state: () => state,
    "term.attach": ({ tab }) => void setTimeout(() => output(tab, screens[tab] ?? screens["*"] ?? "")),
    "term.resize": ({ tab, cols, rows }) => void setTimeout(() => send({ event: "resized", data: { tab, cols, rows } })),
  };
  const tauri = {
    host_connect: (a) => void (frames = a.frames),
    host_send: ({ message: { id, method, params } }) => {
      sent.push({ method, params });
      const ok = method in answers ? answers[method] : (host[method]?.(params) ?? null);
      setTimeout(() => send({ id, ok }));
    },
    host_version: () => "0.0.0",
    "plugin:app|version": () => "0.0.0",
    "plugin:window|is_maximized": () => false,
    "plugin:event|listen": () => ++next,
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: (f) => (callbacks.set(++next, f), next),
    unregisterCallback: (id) => callbacks.delete(id),
    convertFileSrc: (path) => path,
    invoke: async (command, a) => tauri[command]?.(a) ?? null,
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  /** Sends a changed state, as the host does. */
  window.__state = (change) => send({ event: "state", data: Object.assign(state, change) });
}

let server, browser;
let failed = false;
try {
  server = await createServer({ configFile: false, root, cacheDir: join(temp, "vite"), plugins: [react(), tailwind()], logLevel: "error", server: { host: "127.0.0.1", port: 0, hmr: false, watch: null, fs: { strict: false } } });
  await server.listen();
  browser = await chromium.launch({ headless: true, executablePath: browserPath() });
  mkdirSync(outDir, { recursive: true });
  const url = `http://127.0.0.1:${server.httpServer.address().port}/`;
  for (const [name, act] of Object.entries(data.shots)) {
    if (only && !only.includes(name)) continue;
    const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, reducedMotion: "reduce" });
    const page = await context.newPage();
    page.setDefaultTimeout(8_000);
    page.on("pageerror", (e) => ((failed = true), console.error(`${name}: ${e.message}`)));
    await page.addInitScript(fakeTauri, { state: data.state, screens: data.screens, answers: data.answers });
    await page.addInitScript(([key, place]) => localStorage.setItem(key, JSON.stringify(place)), ["shellrunner.ui.v1", data.place]);
    await page.goto(url);
    await page.locator("[data-ws]").first().waitFor({ timeout: 60_000 });
    await page.locator(".term.visible .xterm-screen").waitFor();
    await page.waitForTimeout(600);
    await act?.(page);
    await page.waitForTimeout(400);
    const file = join(outDir, `${prefix}${name}.png`);
    await page.screenshot({ path: file, omitBackground: true });
    console.log(file);
    await context.close();
  }
} finally {
  await browser?.close();
  await server?.close();
  if (link) unlinkSync(link);
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
process.exit(failed ? 1 : 0);
