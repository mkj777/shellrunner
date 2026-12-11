import { invoke } from "@tauri-apps/api/core";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { withPeerWorkspaces } from "../domain/layout";
import type { SetupStatus, State } from "../domain/types";
import { call, connect, PROTOCOL } from "../infra/host";
import { migrate } from "../infra/migrate";
import { applyWanted, focus, newWorkspace, ownWorkspaces, shownThere } from "./commands";
import { app, ask, changed, changedSoon, openDialog } from "./store";

const SKIPPED = "shellrunner.setup.skipped";

/** What the session needs from the terminals, without knowing them. */
export interface Terminals {
  output: (tab: string, data: Uint8Array) => void;
  resize: (tab: string, cols: number, rows: number) => void;
  reset: () => void;
  /** Drops what is shown of tabs that are gone. */
  prune: () => void;
}

let terminals: Terminals;
let notifyAllowed = false;
let starting = true;
let reconnecting = false;

function adopt(next: State) {
  app.host = withPeerWorkspaces(next, shownThere);
  terminals.prune();
  for (const tab of app.messages.keys()) if (!app.host.tabs[tab]) app.messages.delete(tab);
  const list = app.host.workspaces;
  if (!list.some((w) => w.id === app.place.active)) {
    app.place.active = list[0]?.id ?? "";
    focus.shown = "";
  }
  applyWanted();
}

async function ensureWorkspace() {
  if (starting || !app.host || ownWorkspaces().length) return;
  starting = true;
  await newWorkspace().finally(() => (starting = false));
}

function onEvent(name: string, data: any) {
  if (name === "state") {
    adopt(data);
    ensureWorkspace();
    changedSoon();
  } else if (name === "resized") {
    terminals.resize(data.tab, data.cols, data.rows);
  } else if (name === "paired") {
    if (app.dialog?.kind === "pair") openDialog({ ...app.dialog, connected: data.name });
  } else if (name === "linked") {
    const open = app.dialog?.kind;
    if (!open || open === "settings" || open === "pair" || open === "compare") openDialog({ kind: "compare", peer: data.peer, connected: data.name });
  } else if (name === "notify") {
    if (notifyAllowed && app.preferences.notifications && (data.always || !document.hasFocus())) sendNotification({ title: data.title, body: data.body });
  } else if (name === "message") {
    const message = { from: `From ${data.from}`, text: data.text, hint: data.hint };
    app.messages.set(data.tab, [...(app.messages.get(data.tab) ?? []), message].slice(-3));
    changed();
  } else if (name === "delivered") {
    app.messages.delete(data.tab);
    changed();
  } else if (name === "quit") {
    reconnecting = true;
    invoke("exit_app");
  } else if (name === "disconnected") {
    reconnect();
  }
}

async function link(): Promise<{ version: string }> {
  await connect({ event: onEvent, output: (tab, data) => terminals.output(tab, data) });
  const hello = await call<{ version: string }>("hello", { protocol: PROTOCOL, client: "window" });
  terminals.reset();
  focus.reported = undefined;
  return hello;
}

async function load() {
  adopt(await call<State>("state"));
  changed();
}

async function restartHost() {
  await call("host.shutdown").catch(() => {});
  await new Promise((r) => setTimeout(r, 800));
}

async function reconnect() {
  if (reconnecting) return;
  reconnecting = true;
  await new Promise((r) => setTimeout(r, 1000));
  try {
    await link();
    await load();
    reconnecting = false;
  } catch (e) {
    reconnecting = false;
    if (await ask("Connection lost", String(e), "Try again")) reconnect();
  }
}

/** Connects, replacing a session host of another version if the user agrees. */
async function connectHost(): Promise<boolean> {
  let version: string;
  try {
    version = (await link()).version;
  } catch (e) {
    const outdated = String(e).includes("update");
    const retry = await ask(
      outdated ? "Restart the background process?" : "No connection",
      outdated ? "It is from another version of shellrunner. Restarting ends running terminals; agent sessions are resumed." : String(e),
      outdated ? "Restart" : "Try again",
    );
    if (!retry) return false;
    if (outdated) {
      reconnecting = true;
      await restartHost();
      reconnecting = false;
    }
    return connectHost();
  }
  const own = await invoke<string>("host_version").catch(() => version);
  if (version !== own && !restarted && (await keepsTerminals(version))) {
    restarted = true;
    reconnecting = true;
    await restartHost();
    reconnecting = false;
    return connectHost();
  }
  await offerKeeperRestart();
  await load();
  return true;
}

let restarted = false;

/** Whether restarting the running host leaves the terminals running; asks first if it would end them. */
async function keepsTerminals(version: string): Promise<boolean> {
  if (await call("background.status").then(() => true, () => false)) return true;
  const { agents } = await call<{ agents: string[] }>("host.info").catch(() => ({ agents: [] as string[] }));
  const list = agents.length ? ` Running agents, which are resumed afterwards: ${agents.join(", ")}.` : "";
  return ask("Restart the background process?", `It still runs version ${version}. Restarting ends running programs.${list}`, "Restart", "Later");
}

/** The terminal keeper of another version cannot be replaced without ending terminals, so only then the user decides. */
async function offerKeeperRestart() {
  const status = await call<{ error: string | null }>("background.status").catch(() => null);
  if (!status?.error?.includes("another version")) return;
  const { agents } = await call<{ agents: string[] }>("host.info");
  const list = agents.length ? ` Running agents, which are resumed afterwards: ${agents.join(", ")}.` : "";
  if (await ask("Quit shellrunner completely?", `The terminal keeper is from another version. Quitting it ends running terminals.${list}`, "Quit and start again", "Later")) {
    await call("background.quit").catch(() => {});
    await new Promise((r) => setTimeout(r, 800));
    restarted = false;
    await invoke("restart_app");
  }
}

/** Ends the terminals, the terminal keeper and the session host, then the window. */
export async function quitEverything() {
  const { agents } = await call<{ agents: string[] }>("host.info").catch(() => ({ agents: [] as string[] }));
  const list = agents.length ? ` Running agents: ${agents.join(", ")}.` : "";
  if (!(await ask("Quit shellrunner completely?", `This ends all terminals, agents and the background processes.${list}`, "Quit"))) return;
  reconnecting = true;
  await call("background.quit").catch(() => {});
  await invoke("exit_app");
}

async function offerSetup() {
  if (localStorage.getItem(SKIPPED)) return;
  const status = await call<SetupStatus>("setup.status").catch(() => null);
  if (!status || (status.consented && status.requirements.every((r) => r.found || r.name.includes("optional")))) return;
  openDialog({ kind: "setup", status, onSkip: () => localStorage.setItem(SKIPPED, "1") });
}

export async function startSession(sink: Terminals) {
  terminals = sink;
  await invoke("browser_close_all").catch(() => {});
  if (await connectHost()) await migrate(!app.host?.workspaces.length).catch(() => {});
  await load().catch(() => {});
  starting = false;
  await ensureWorkspace();
  await offerSetup();

  notifyAllowed = await isPermissionGranted().catch(() => false);
  if (!notifyAllowed) notifyAllowed = (await requestPermission().catch(() => "denied")) === "granted";
}
