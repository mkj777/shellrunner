import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { asksAgain, keeperCompatible, restartEverythingText, restartSteps } from "../domain/lifecycle";
import { isMac } from "../infra/platform";
import { endBackground, hostInfo, keeperProtocol, resumeAfterFailedEnd } from "./session";
import { app, changed, choose } from "./store";

const LATER = "shellrunner.update.later";
const SIX_HOURS = 6 * 60 * 60 * 1000;
let found: Update | null = null;

function status(text: string | null) {
  app.update.status = text;
  changed();
}

async function checkForUpdate(): Promise<boolean> {
  found ??= await check();
  if (found) {
    app.update.version = found.version;
    changed();
  }
  return !!found;
}

export function startUpdateChecks() {
  getVersion()
    .then((v) => {
      app.update.current = v;
      changed();
    })
    .catch(() => {});
  if (import.meta.env.DEV) return;
  checkForUpdate()
    .then(async (newer) => {
      if (newer && found && asksAgain(localStorage.getItem(LATER), found.version)) await installUpdate();
    })
    .catch(() => {});
  setInterval(() => found || checkForUpdate().catch(() => {}), SIX_HOURS);
}

export async function checkNow() {
  status("Checking …");
  try {
    status((await checkForUpdate()) ? null : `shellrunner ${app.update.current} is up to date`);
  } catch {
    status("Could not check for updates");
  }
}

export async function installUpdate() {
  if (!found || app.update.installing) return;
  app.update.installing = true;
  try {
    if (!app.update.ready) {
      let total = 0;
      let done = 0;
      await found.download((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") {
          done += e.data.chunkLength;
          status(total ? `Downloading … ${Math.round((done / total) * 100)} %` : "Downloading …");
        }
        if (e.event === "Finished") status(null);
      });
      app.update.ready = true;
    }
    app.update.installing = false;
    changed();
    await askRestart(found);
  } catch (err) {
    app.update.installing = false;
    status(`Update failed: ${err}`);
  }
}

/** Offers to restart into the downloaded version; closing the question means later. */
async function askRestart(update: Update) {
  const [info, running] = await Promise.all([hostInfo(), keeperProtocol()]);
  const everything = restartEverythingText(info);
  const stays = keeperCompatible(running, (update.rawJson as { keeper_protocol?: unknown }).keeper_protocol);
  const pick = stays
    ? await choose(`Restart for ${update.version}?`, `Restart window keeps every terminal and agent running. Restart everything also replaces the terminal keeper. ${everything}`, "Restart window", "Restart everything")
    : await choose(
        `Restart for ${update.version}?`,
        `The terminal keeper of ${update.version} cannot take over the running one, so terminals cannot stay. ${everything}`,
        "Later",
        "Restart everything",
      );
  if (!pick || (!stays && pick === 1)) {
    localStorage.setItem(LATER, update.version);
    return;
  }
  localStorage.removeItem(LATER);
  app.update.installing = true;
  changed();
  let ended = false;
  try {
    for (const step of restartSteps(!stays || pick === 2, isMac)) {
      if (step === "end") {
        ended = true;
        await endBackground();
      } else if (step === "install") await update.install();
      else await relaunch();
    }
  } catch (err) {
    if (ended) resumeAfterFailedEnd();
    app.update.installing = false;
    status(`Update failed: ${err}`);
  }
}
