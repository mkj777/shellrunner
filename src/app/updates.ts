import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { app, changed } from "./store";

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
  checkForUpdate().catch(() => {});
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
  let total = 0;
  let done = 0;
  try {
    await found.downloadAndInstall((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      if (e.event === "Progress") {
        done += e.data.chunkLength;
        status(total ? `Downloading … ${Math.round((done / total) * 100)} %` : "Downloading …");
      }
      if (e.event === "Finished") status("Installing …");
    });
    await relaunch();
  } catch (err) {
    app.update.installing = false;
    status(`Update failed: ${err}`);
  }
}
