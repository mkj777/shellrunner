import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { asksAgain, keeperCompatible, restartEverythingText, restartSteps } from "../domain/lifecycle";
import { isMac } from "../infra/platform";
import { endBackground, hostInfo, keeperProtocol, resumeAfterFailedEnd, showAfterRestart } from "./session";
import { app, changed, choose, dialogsClosed } from "./store";

const LATER = "shellrunner.update.later";
const SIX_HOURS = 6 * 60 * 60 * 1000;
let found: Update | null = null;
let turns = 0;

function status(text: string | null) {
  app.update.status = text;
  changed();
}

/** The updater; in a dev build a test may put a release of its own in `window.__shellrunnerUpdate`. */
const lookForUpdate = (): Promise<Update | null> =>
  (import.meta.env.DEV && (window as { __shellrunnerUpdate?: () => Promise<Update | null> }).__shellrunnerUpdate?.()) || check();

async function checkForUpdate(): Promise<boolean> {
  found ??= await lookForUpdate();
  if (found) {
    app.update.version = found.version;
    changed();
  }
  return !!found;
}

/** Looks for updates; `started` ends once the session is connected and its own questions are open or answered. */
export function startUpdateChecks(started: Promise<void>) {
  getVersion()
    .then((v) => {
      app.update.current = v;
      changed();
    })
    .catch(() => {});
  if (import.meta.env.DEV) return;
  returnToUpdate(started).catch(() => {});
  setInterval(() => found || checkForUpdate().catch(() => {}), SIX_HOURS);
}

/** Asks by itself about the version that was put off, without covering another dialog. */
export async function returnToUpdate(started: Promise<void>) {
  if (!(await checkForUpdate()) || !asksAgain(localStorage.getItem(LATER), found!.version)) return;
  await started;
  if (app.host) await installUpdate(() => dialogsClosed());
}

export async function checkNow() {
  status("Checking …");
  try {
    status((await checkForUpdate()) ? null : `shellrunner ${app.update.current} is up to date`);
  } catch {
    status("Could not check for updates");
  }
}

async function busy(work: () => Promise<void>) {
  app.update.installing = true;
  changed();
  try {
    await work();
  } finally {
    app.update.installing = false;
    changed();
  }
}

async function download(update: Update) {
  if (app.update.ready) return;
  let total = 0;
  let done = 0;
  await update.download((e) => {
    if (e.event === "Started") total = e.data.contentLength ?? 0;
    if (e.event === "Progress") {
      done += e.data.chunkLength;
      status(total ? `Downloading … ${Math.round((done / total) * 100)} %` : "Downloading …");
    }
    if (e.event === "Finished") status(null);
  });
  app.update.ready = true;
}

/** Downloads the update found and asks how to restart once `free` resolves; a later call replaces one that still waits. */
async function installUpdate(free: () => Promise<void>) {
  if (!found || app.update.installing) return;
  const update = found;
  const turn = ++turns;
  app.update.status = null;
  try {
    await busy(() => download(update));
    await free();
    if (turn === turns) await busy(() => askRestart(update));
  } catch (err) {
    status(`Update failed: ${err}`);
  }
}

export const installNow = () => installUpdate(() => dialogsClosed("settings"));

/** Offers to restart into the downloaded version; closing the question means later. */
async function askRestart(update: Update) {
  const [info, running] = await Promise.all([hostInfo(), keeperProtocol()]);
  const everything = restartEverythingText(info);
  const stays = keeperCompatible(running, (update.rawJson as { keeper_protocol?: unknown }).keeper_protocol);
  localStorage.setItem(LATER, update.version);
  const pick = stays
    ? await choose(`Restart for ${update.version}?`, `Restart window keeps every terminal and agent running. Restart everything also replaces the terminal keeper. ${everything}`, "Restart window", "Restart everything")
    : await choose(
        `Restart for ${update.version}?`,
        `The terminal keeper of ${update.version} cannot take over the running one, so terminals cannot stay. ${everything}`,
        "Later",
        "Restart everything",
      );
  if (!pick || (!stays && pick === 1)) return;
  showAfterRestart(true);
  let ended = false;
  try {
    for (const step of restartSteps(pick === 2, isMac)) {
      if (step === "end") {
        ended = true;
        await endBackground();
      } else if (step === "install") await update.install();
      else await relaunch();
    }
  } catch (err) {
    showAfterRestart(false);
    if (ended) resumeAfterFailedEnd();
    throw err;
  }
}
