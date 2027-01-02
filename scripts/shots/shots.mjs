import { chromium } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { createServer, loadConfigFromFile } from "vite";
import * as sample from "./data.mjs";

const USAGE = "pnpm shots [folder] [--ref origin/main] [--data file.mjs] [--only name,name] [--prefix text] [--size 1440x900]";
const repo = resolve(import.meta.dirname, "../..");

function stop(message) {
  console.error(`shots: ${message}`);
  process.exit(2);
}

function readArgs() {
  try {
    const text = { type: "string" };
    return parseArgs({ allowPositionals: true, options: { ref: text, data: text, only: text, prefix: text, size: text } });
  } catch (e) {
    return stop(`${e.message}\n${USAGE}`);
  }
}
const { values, positionals } = readArgs();
if (positionals.length > 1) stop(USAGE);
const outDir = resolve(positionals[0] ?? join(repo, "test-results/shots"));
const size = /^(\d+)x(\d+)$/.exec(values.size ?? "1440x900");
if (!size) stop(`--size ${values.size} is not like 1440x900`);

const data = { ...sample };
if (values.data) {
  const change = (await import(pathToFileURL(resolve(values.data)).href)).default;
  if (typeof change !== "function") stop(`${values.data} has no function as its default export`);
  await change(data);
}
const names = values.only?.split(",") ?? Object.keys(data.shots);
const unknown = names.filter((name) => !(name in data.shots));
if (unknown.length) stop(`no picture named ${unknown.join(", ")}; there are ${Object.keys(data.shots).join(", ")}`);

/** Unpacks a commit into `temp` and lends it the packages of this checkout. */
function checkout(ref, temp) {
  const tree = join(temp, "tree");
  const archive = join(temp, "tree.tar");
  mkdirSync(tree);
  execFileSync("git", ["-C", repo, "archive", "-o", archive, ref]);
  const tar = process.platform === "win32" ? join(process.env.SystemRoot, "System32/tar.exe") : "tar";
  execFileSync(tar, ["-xf", archive, "-C", tree]);
  symlinkSync(join(repo, "node_modules"), join(tree, "node_modules"), "junction");
  return tree;
}

/** Runs in the page before the app: answers what the app asks Tauri and the session host. */
function fakeTauri({ state, screens, answers, chats }) {
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    return kind.startsWith("webgl") ? null : getContext.call(this, kind, ...rest);
  };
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
    "chat.get": ({ tab }) => chats[tab] ?? null,
    "term.attach": ({ tab }) => void setTimeout(() => output(tab, screens[tab] ?? screens["*"] ?? "")),
    "term.resize": ({ tab, cols, rows }) => void setTimeout(() => send({ event: "resized", data: { tab, cols, rows } })),
  };
  const tauri = {
    host_connect: (a) => void (frames = a.frames),
    host_send: ({ message: { id, method, params } }) => {
      const answered = method in answers || method in host;
      sent.push({ method, params, answered });
      const ok = method in answers ? answers[method] : (host[method]?.(params) ?? null);
      setTimeout(() => send(ok?.refused ? { id, error: ok.refused } : { id, ok }));
    },
    host_version: () => "0.0.0",
    "plugin:app|version": () => "0.0.0",
    "plugin:window|is_maximized": () => false,
    "plugin:window|is_visible": () => true,
    "plugin:window|is_minimized": () => false,
    "plugin:event|listen": () => ++next,
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++next,
    unregisterCallback() {},
    convertFileSrc: (path) => path,
    invoke: async (command, a) => tauri[command]?.(a) ?? null,
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__answer = (method, value) => (answers[method] = value);
  window.__state = (change) => send({ event: "state", data: Object.assign(state, change) });
}

/** Takes one picture and returns the errors of the page. */
async function shoot(browser, url, name) {
  const errors = [];
  const context = await browser.newContext({
    viewport: { width: Number(size[1]), height: Number(size[2]) },
    deviceScaleFactor: 2,
    reducedMotion: "reduce",
  });
  const page = await context.newPage();
  page.setDefaultTimeout(8_000);
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  try {
    await page.addInitScript(fakeTauri, { state: data.state, screens: data.screens, answers: data.answers, chats: data.chats ?? {} });
    await page.addInitScript((place) => localStorage.setItem("shellrunner.ui.v1", JSON.stringify(place)), data.place);
    await page.addInitScript((place) => place && localStorage.setItem("shellrunner.chat.v1", JSON.stringify(place)), data.chatPlace);
    const broken = page.waitForEvent("pageerror", { timeout: 0 }).then(() => Promise.reject(new Error("the app did not start")));
    broken.catch(() => {});
    await page.goto(url, { waitUntil: "commit", timeout: 60_000 });
    const empty = !data.state.workspaces.length && !data.state.peers.some((p) => p.workspaces.length);
    const chats = data.state.settings.chatView;
    await Promise.race([page.locator(chats ? ".cv" : empty ? "[data-ws-list]" : "[data-ws]").first().waitFor({ timeout: 60_000 }), broken]);
    if (!empty && !chats) await page.locator(".term.visible .xterm-screen").waitFor();
    await page.waitForTimeout(600);
    await data.shots[name]?.(page);
    await page.waitForTimeout(400);
    const file = join(outDir, `${values.prefix ?? ""}${name}.png`);
    await page.screenshot({ path: file, omitBackground: true });
    console.log(file);
  } catch (e) {
    errors.push(e.message);
  }
  if (errors.length) {
    const open = await page.evaluate(() => window.__sent?.filter((s) => !s.answered).map((s) => s.method) ?? []).catch(() => []);
    if (open.length) errors.push(`answered with null: ${[...new Set(open)].join(", ")}`);
  }
  await context.close();
  return errors;
}

const temp = mkdtempSync(join(tmpdir(), "shellrunner-shots-"));
process.on("exit", () => {
  try {
    unlinkSync(join(temp, "tree/node_modules"));
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
  }
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
});
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => process.exit(130));

const root = values.ref ? checkout(values.ref, temp) : repo;
const { config } = await loadConfigFromFile({ command: "serve", mode: "development" }, undefined, root);
const server = await createServer({
  ...config,
  configFile: false,
  root,
  cacheDir: join(temp, "vite"),
  logLevel: "error",
  server: { host: "127.0.0.1", port: 0, hmr: false, watch: null, fs: { strict: false } },
});
await server.listen();
const browser = await chromium.launch();
mkdirSync(outDir, { recursive: true });
const url = `http://127.0.0.1:${server.httpServer.address().port}/`;
let failed = false;
const queue = [...names];
async function work() {
  for (let name = queue.shift(); name; name = queue.shift())
    for (const error of await shoot(browser, url, name)) {
      failed = true;
      console.error(`${name}: ${error}`);
    }
}
await Promise.all(Array.from({ length: 4 }, work));
await browser.close();
await server.close();
process.exit(failed ? 1 : 0);
