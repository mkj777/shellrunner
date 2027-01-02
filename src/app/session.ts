import { invoke } from "@tauri-apps/api/core";
import { show as showApp } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { withPeerWorkspaces } from "../domain/layout";
import { quitQuestion, restartEverythingText, type HostInfo } from "../domain/lifecycle";
import { isOutdated } from "../domain/settings";
import type { BackgroundStatus, SetupStatus, State } from "../domain/types";
import type { Keeper } from "../domain/update";
import { call, callWithin, connect, hostEnded, isConnected, LOST, NO_ANSWER, PROTOCOL } from "../infra/host";
import { isMac } from "../infra/platform";
import { migrate } from "../infra/migrate";
import { forgetWatched, onChat, onLive, onNote, onUnsent } from "./chat";
import { onWork } from "./work";
import { applyWanted, closedHere, focus, shownThere } from "./commands";
import { app, ask, changed, changedSoon, openDialog } from "./store";

const SKIPPED = "shellrunner.setup.skipped";

/** What the session needs from the terminals, without knowing them. */
export interface Terminals {
  output: (tab: string, data: Uint8Array) => void;
  resize: (tab: string, cols: number, rows: number) => void;
  navigate: (tab: string, url: string) => void;
  reset: () => void;
  /** Drops what is shown of tabs that are gone. */
  prune: () => void;
}

let terminals: Terminals;
let notifyAllowed = false;
let reconnecting = false;
let restarting = false;

function adopt(next: State) {
  if (app.host?.stuck && !next.stuck) terminals.reset();
  const had = app.host?.workspaces ?? [];
  app.host = withPeerWorkspaces(next, shownThere);
  terminals.prune();
  const list = app.host.workspaces;
  if (had.length && !list.length) app.unasked = had.some((w) => w.peer && w.id !== closedHere);
  if (!list.some((w) => w.id === app.place.active)) {
    app.place.active = list[0]?.id ?? "";
    focus.shown = "";
  }
  applyWanted();
}

function onEvent(name: string, data: any) {
  if (name === "state") {
    adopt(data);
    changedSoon();
  } else if (name === "chat") {
    onChat(data);
  } else if (name === "work") {
    onWork(data);
  } else if (name === "chat.live") {
    onLive(data);
  } else if (name === "chat.note") {
    onNote(data);
  } else if (name === "chat.unsent") {
    onUnsent(data);
  } else if (name === "resized") {
    terminals.resize(data.tab, data.cols, data.rows);
  } else if (name === "navigate") {
    if (data.url) terminals.navigate(data.tab, data.url);
  } else if (name === "paired") {
    if (app.dialog?.kind === "pair") openDialog({ ...app.dialog, connected: data.name });
  } else if (name === "linked") {
    const open = app.dialog?.kind;
    if (!open || open === "settings" || open === "pair" || open === "compare") openDialog({ kind: "compare", peer: data.peer, connected: data.name });
  } else if (name === "notify") {
    if (notifyAllowed && app.preferences.notifications && (data.always || !document.hasFocus())) sendNotification({ title: data.title, body: data.body });
  } else if (name === "quit") {
    reconnecting = true;
    if (!restarting) invoke("exit_app");
  } else if (name === "disconnected") {
    forgetWatched();
    reconnect();
  }
}

function setLink(link: typeof app.link) {
  if (app.link === link) return;
  app.link = link;
  changed();
}

/** After this the user is offered a new host; a host that only starts slowly still gets its answer in. */
const HELLO_WITHIN = 12_000;
const ALIVE_EVERY = 5_000;

/** Asks the host for a sign of life; any answer is one, also that it does not know the question. */
async function lookAlive() {
  if (app.link === "connecting" || reconnecting || tryAgain) return;
  const silent = await callWithin(ALIVE_EVERY, "ping").then(
    () => false,
    (e) => e === NO_ANSWER,
  );
  if (!reconnecting && !tryAgain) setLink(silent ? "silent" : "ready");
}

/** Goes on with a connection that failed or still waits, once the user asks for it. */
let tryAgain: (() => void) | null = null;
/** The ending of a silent host that the user asked for and no new connection has followed yet. */
let replacing: Promise<void> | null = null;

async function hostFailed() {
  if (!replacing) {
    setLink("silent");
    await new Promise<void>((go) => (tryAgain = go));
    tryAgain = null;
  }
  await replacing;
  replacing = null;
  setLink("connecting");
}

/** Ends a host that does not answer and connects to a new one. The terminals are not its own, so they stay. */
export async function replaceSilentHost() {
  const waits = tryAgain;
  setLink("connecting");
  replacing = invoke("end_by_force", { everything: false })
    .catch(() => {})
    .then(() => waits?.());
  await replacing;
}

/** Waits for the answer to `hello` however long the host takes to start, unless the user gives up on it. */
async function greet() {
  const late = setTimeout(() => setLink("silent"), HELLO_WITHIN);
  const givenUp = new Promise<never>((_, no) => (tryAgain = () => no(NO_ANSWER)));
  try {
    return await Promise.race([call<{ version: string }>("hello", { protocol: PROTOCOL, client: "window" }), givenUp]);
  } finally {
    clearTimeout(late);
    tryAgain = null;
  }
}

/** A host that is just ending still lets a window in but is gone before it answers; the next try finds or starts the one after it. */
async function connectAndGreet(tries = 5): Promise<{ version: string }> {
  let connected = false;
  try {
    await connect({ event: onEvent, output: (tab, data) => terminals.output(tab, data) });
    connected = true;
    return await greet();
  } catch (e) {
    const lost = e === LOST || (connected && !isConnected());
    if (!lost || e === NO_ANSWER || !tries) throw e;
  }
  await new Promise((r) => setTimeout(r, 300));
  return connectAndGreet(tries - 1);
}

async function link(): Promise<{ version: string }> {
  const hello = await connectAndGreet();
  replacing = null;
  setLink("ready");
  terminals.reset();
  focus.reported = undefined;
  return hello;
}

async function load() {
  adopt(await callWithin<State>(HELLO_WITHIN, "state"));
  changed();
}

async function restartHost() {
  await callWithin(ALIVE_EVERY, "host.shutdown").catch(() => {});
  if (!(await hostEnded())) await invoke("end_by_force", { everything: false }).catch(() => {});
}

async function reconnect() {
  if (reconnecting) return;
  reconnecting = true;
  setLink("connecting");
  await new Promise((r) => setTimeout(r, 1000));
  try {
    await link();
    await load();
    reconnecting = false;
  } catch {
    await hostFailed();
    reconnecting = false;
    reconnect();
  }
}

/** Connects, replacing a session host of another version. */
async function connectHost(): Promise<boolean> {
  let version = "";
  // Until this is connected, a lost connection is retried here and not by `reconnect`.
  reconnecting = true;
  try {
    version = (await link()).version;
  } catch (e) {
    if (!String(e).includes("update")) {
      await hostFailed();
      return connectHost();
    }
  }
  reconnecting = false;
  const own = await invoke<string>("host_version").catch(() => version);
  if (version !== own && !restarted && (await mayReplaceHost())) {
    restarted = true;
    reconnecting = true;
    await restartHost();
    reconnecting = false;
    return connectHost();
  }
  if (!version) return false;
  await offerKeeperRestart();
  await load();
  return true;
}

let restarted = false;

/** A host that knows no terminal keeper holds the terminals itself, so only then the user decides. */
async function mayReplaceHost(): Promise<boolean> {
  if (await call("background.status").then(() => true, () => false)) return true;
  return ask("Restart everything?", `Another version still runs in the background. ${restartEverythingText(null)}`, "Restart everything", "Later");
}

/** The terminal keeper of another version cannot be replaced without ending terminals, so only then the user decides. */
async function offerKeeperRestart() {
  if (!isOutdated(await call<BackgroundStatus>("background.status").catch(() => null))) return;
  const text = `Your terminals run in another version. ${restartEverythingText(await hostInfo())}`;
  if (await ask("Restart everything?", text, "Restart everything", "Later")) await endAndRestart();
}

/** What runs, or null when the host cannot be asked. */
export const hostInfo = () => callWithin<HostInfo>(ALIVE_EVERY, "host.info").catch(() => null);

/** The keeper that holds the terminals now, or null when it does not say what it is. */
export const runningKeeper = () => callWithin<{ keeper?: Keeper | null }>(ALIVE_EVERY, "background.status").then((s) => s.keeper ?? null, () => null);

/** Ends terminals, keeper and session host; the window is left to the caller. A host that just gave no answer is not asked again. */
export async function endBackground(answers = true) {
  reconnecting = true;
  restarting = true;
  const told = answers && (await callWithin(ALIVE_EVERY, "background.quit").then(() => true, () => false));
  if (!told || !(await hostEnded())) await invoke("end_by_force", { everything: true }).catch(() => {});
}

const SHOW = "shellrunner.show";

/** A restart passes on `--hidden` of a start at login; the note makes the next window show itself all the same. */
export const showAfterRestart = (on: boolean) => (on ? localStorage.setItem(SHOW, "1") : localStorage.removeItem(SHOW));

async function endAndRestart() {
  showAfterRestart(true);
  await endBackground();
  await invoke("restart_app");
}

/** Connects the window to a new host again after an ending that did not lead to a restart. */
export function resumeAfterFailedEnd() {
  restarting = false;
  reconnecting = false;
  reconnect();
}

async function showWindow() {
  if (isMac) await showApp();
  const win = getCurrentWindow();
  await win.unminimize();
  await win.show();
  await win.setFocus();
}

let quitting = false;

/** The one way to quit: asks only when a terminal process runs or an agent works. */
export async function quitShellrunner() {
  if (quitting) return showWindow().catch(() => {});
  quitting = true;
  try {
    const info = await hostInfo();
    const question = info && quitQuestion(info);
    if (question) {
      await showWindow().catch(() => {});
      if (!(await ask("Quit shellrunner?", question, "Quit"))) return;
    }
    await quitNow(info !== null);
  } finally {
    quitting = false;
  }
}

/** Starts the window and the session host again, both from the installed version; the keeper goes on with the terminals. */
export async function restartWindow() {
  showAfterRestart(true);
  reconnecting = true;
  try {
    await restartHost();
    await invoke("restart_app");
  } catch (e) {
    showAfterRestart(false);
    resumeAfterFailedEnd();
    throw e;
  }
}

export async function restartEverything() {
  if (await ask("Restart everything?", restartEverythingText(await hostInfo()), "Restart everything")) await endAndRestart();
}

/** The window goes at once; its program ends last, so that it can end what does not answer. */
async function quitNow(answers: boolean) {
  await getCurrentWindow().hide().catch(() => {});
  await endBackground(answers);
  await invoke("exit_app");
}

const TRAY_HINT = "shellrunner.hint.tray";

/** Closing the window only hides it; the first time ever, a notice says where it went. */
export async function hideWindow() {
  await getCurrentWindow().hide();
  noteHidden();
}

export function noteHidden() {
  if (!notifyAllowed || localStorage.getItem(TRAY_HINT)) return;
  localStorage.setItem(TRAY_HINT, "1");
  sendNotification({ title: "shellrunner", body: isMac ? "shellrunner keeps running in the Dock. Quit it with Cmd+Q." : "shellrunner keeps running in the tray. Quit it there." });
}

async function offerSetup() {
  const status = await call<SetupStatus>("setup.status").catch(() => null);
  if (!status) return;
  if (localStorage.getItem(SKIPPED) || (status.consented && status.requirements.every((r) => r.found || r.optional))) return;
  openDialog({ kind: "setup", status, onSkip: () => localStorage.setItem(SKIPPED, "1") });
}

export async function startSession(sink: Terminals) {
  terminals = sink;
  if (localStorage.getItem(SHOW)) {
    showAfterRestart(false);
    await showWindow().catch(() => {});
  }
  setInterval(lookAlive, ALIVE_EVERY);
  await invoke("browser_close_all").catch(() => {});
  if (await connectHost()) await migrate(!app.host?.workspaces.length).catch(() => {});
  await load().catch(() => {});
  await offerSetup();

  notifyAllowed = await isPermissionGranted().catch(() => false);
  if (!notifyAllowed) notifyAllowed = (await requestPermission().catch(() => "denied")) === "granted";
}
