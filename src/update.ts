// Auto-update: checks for a new release on start and every 6 hours (signed installers,
// latest.json in the GitHub release) and shows a notice at the bottom of the sidebar.
// The settings have a "Check for updates" button that turns into "Install" when one exists.
// Installs only on click.

import { getVersion } from "@tauri-apps/api/app";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

const SIX_HOURS = 6 * 60 * 60 * 1000;

let found: Update | null = null;
let installing = false;
let sidebar: HTMLElement | null = null;
/** Installing quits shellrunner and ends every terminal, so the app may ask first */
let confirmInstall: () => boolean = () => true;
/** Everyone who shows the update state (sidebar notice, settings row) */
const listeners = new Set<(status: string | null) => void>();

export function startUpdateChecks(host: HTMLElement, confirm: () => boolean) {
  sidebar = host;
  confirmInstall = confirm;
  if (import.meta.env.DEV) return;
  checkForUpdate().catch(() => {});
  setInterval(() => found || checkForUpdate().catch(() => {}), SIX_HOURS);
}

/** Asks GitHub for a newer release. Throws if the check itself fails. */
export async function checkForUpdate(): Promise<Update | null> {
  if (found) return found;
  const update = await check();
  if (update) {
    found = update;
    renderSidebar();
  }
  return found;
}

function setStatus(status: string | null) {
  for (const l of listeners) l(status);
}

async function install() {
  if (!found || installing || !confirmInstall()) return;
  installing = true;
  let total = 0;
  let done = 0;
  try {
    await found.downloadAndInstall((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      if (e.event === "Progress") {
        done += e.data.chunkLength;
        setStatus(total ? `Downloading … ${Math.round((done / total) * 100)} %` : "Downloading …");
      }
      if (e.event === "Finished") setStatus("Installing …");
    });
    // On Windows the installer usually quits shellrunner itself; otherwise restart here
    await relaunch();
  } catch (err) {
    installing = false;
    setStatus(`Update failed: ${err}`);
  }
}

function renderSidebar() {
  if (!sidebar || !found) return;
  const host = sidebar;
  host.innerHTML = `<span class="update-text">shellrunner ${found.version} is available</span>
    <button class="btn primary sm" data-install>Install</button>`;
  host.hidden = false;
  const btn = host.querySelector<HTMLButtonElement>("[data-install]")!;
  const text = host.querySelector<HTMLElement>(".update-text")!;
  listeners.add((status) => {
    btn.disabled = installing;
    if (status) text.textContent = status;
  });
  btn.addEventListener("click", install);
}

/** Settings row: current version, "Check for updates", which becomes "Install x.y.z" */
export async function mountUpdateSetting(row: HTMLElement) {
  const label = row.querySelector<HTMLElement>("[data-update-label]")!;
  const btn = row.querySelector<HTMLButtonElement>("[data-update-btn]")!;
  const version = await getVersion().catch(() => "");

  const show = (status?: string) => {
    if (!row.isConnected) return;
    label.textContent = status ?? (version ? `shellrunner ${version}` : "shellrunner");
    btn.disabled = installing;
    btn.classList.toggle("primary", !!found);
    btn.textContent = found ? `Install ${found.version}` : "Check for updates";
  };
  const listener = (status: string | null) => (row.isConnected ? show(status ?? undefined) : listeners.delete(listener));
  listeners.add(listener);
  show();

  btn.addEventListener("click", async () => {
    if (found) return install();
    btn.disabled = true;
    btn.textContent = "Checking …";
    try {
      show((await checkForUpdate()) ? undefined : `shellrunner ${version} is up to date`);
    } catch {
      show("Could not check for updates");
    }
  });
}
