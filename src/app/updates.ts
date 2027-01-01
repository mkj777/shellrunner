import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { asksAgain, restartSteps } from "../domain/lifecycle";
import { offerOf, type Announced } from "../domain/update";
import { isMac } from "../infra/platform";
import { endBackground, hostInfo, resumeAfterFailedEnd, runningKeeper, showAfterRestart } from "./session";
import { app, askInstall, changed, dialogsClosed } from "./store";

const LATER = "shellrunner.update.later";
const HIDDEN = "shellrunner.update.hidden";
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
    app.update.hidden = localStorage.getItem(HIDDEN);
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

/** Takes the hint of this version out of the sidebar; Settings still installs it. */
export function hideUpdate() {
  localStorage.setItem(HIDDEN, app.update.version!);
  localStorage.removeItem(LATER);
  app.update.hidden = app.update.version;
  changed();
}

export async function checkNow() {
  localStorage.removeItem(HIDDEN);
  app.update.hidden = null;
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

/** Downloads the update found and asks to install it once `free` resolves; a later call replaces one that still waits. */
async function installUpdate(free: () => Promise<void>) {
  if (!found || app.update.installing) return;
  const update = found;
  const turn = ++turns;
  app.update.status = null;
  try {
    await busy(() => download(update));
    await free();
    if (turn === turns) await busy(() => askInstallNow(update));
  } catch (err) {
    status(`Update failed: ${err}`);
  }
}

export const installNow = () => installUpdate(() => dialogsClosed("settings"));

async function currentOffer(update: Update) {
  return offerOf(update.version, update.rawJson as Announced, app.update.current || update.currentVersion, await runningKeeper());
}

/** Looks again what the update found would do to the terminals that run now. */
export async function refreshOffer() {
  const update = found;
  if (!update) return;
  const offer = await currentOffer(update);
  if (update !== found) return;
  app.update.offer = offer;
  changed();
}

/** Asks to install the downloaded version; closing the question means later. */
async function askInstallNow(update: Update) {
  const [info, offer] = await Promise.all([hostInfo(), currentOffer(update)]);
  app.update.offer = offer;
  localStorage.setItem(LATER, update.version);
  const pick = await askInstall(offer, info);
  if (!pick) return;
  showAfterRestart(true);
  let ended = false;
  try {
    for (const step of restartSteps(pick === "everything", isMac)) {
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
