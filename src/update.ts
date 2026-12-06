// Auto-Update: prüft beim Start und dann alle 6 Stunden auf ein neues Release (signiert,
// latest.json im GitHub-Release) und zeigt unten in der Seitenleiste einen Hinweis.
// Installiert wird erst auf Klick.

import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

const SIX_HOURS = 6 * 60 * 60 * 1000;

export function startUpdateChecks(host: HTMLElement) {
  if (import.meta.env.DEV) return;
  let shown: Update | null = null;

  const run = async () => {
    if (shown) return;
    const update = await check().catch(() => null);
    if (!update) return;
    shown = update;
    render(host, update);
  };
  run();
  setInterval(run, SIX_HOURS);
}

function render(host: HTMLElement, update: Update) {
  host.innerHTML = `<span class="update-text">wmux ${update.version} ist da</span>
    <button class="btn primary sm" data-install>Installieren</button>`;
  host.hidden = false;
  const btn = host.querySelector<HTMLButtonElement>("[data-install]")!;
  const text = host.querySelector<HTMLElement>(".update-text")!;
  btn.addEventListener("click", async () => {
    btn.disabled = true;
    let total = 0;
    let done = 0;
    try {
      await update.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") {
          done += e.data.chunkLength;
          text.textContent = total ? `Lädt … ${Math.round((done / total) * 100)} %` : "Lädt …";
        }
        if (e.event === "Finished") text.textContent = "Wird installiert …";
      });
      // Unter Windows beendet der Installer wmux meist selbst; sonst hier neu starten
      await relaunch();
    } catch (err) {
      text.textContent = `Update fehlgeschlagen: ${err}`;
      btn.disabled = false;
    }
  });
}
