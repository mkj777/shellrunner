// Auto-update: checks for a new release on start and every 6 hours (signed,
// latest.json in the GitHub release) and shows a notice at the bottom of the sidebar.
// Installs only on click.

import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

const SIX_HOURS = 6 * 60 * 60 * 1000;

/** confirmInstall: installing quits wmux and ends every terminal, so the app may ask first */
export function startUpdateChecks(host: HTMLElement, confirmInstall: () => boolean) {
  if (import.meta.env.DEV) return;
  let shown: Update | null = null;

  const run = async () => {
    if (shown) return;
    const update = await check().catch(() => null);
    if (!update) return;
    shown = update;
    render(host, update, confirmInstall);
  };
  run();
  setInterval(run, SIX_HOURS);
}

function render(host: HTMLElement, update: Update, confirmInstall: () => boolean) {
  host.innerHTML = `<span class="update-text">wmux ${update.version} is available</span>
    <button class="btn primary sm" data-install>Install</button>`;
  host.hidden = false;
  const btn = host.querySelector<HTMLButtonElement>("[data-install]")!;
  const text = host.querySelector<HTMLElement>(".update-text")!;
  btn.addEventListener("click", async () => {
    if (!confirmInstall()) return;
    btn.disabled = true;
    let total = 0;
    let done = 0;
    try {
      await update.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") {
          done += e.data.chunkLength;
          text.textContent = total ? `Downloading … ${Math.round((done / total) * 100)} %` : "Downloading …";
        }
        if (e.event === "Finished") text.textContent = "Installing …";
      });
      // On Windows the installer usually quits wmux itself; otherwise restart here
      await relaunch();
    } catch (err) {
      text.textContent = `Update failed: ${err}`;
      btn.disabled = false;
    }
  });
}
