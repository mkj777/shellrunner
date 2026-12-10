import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { suppressBrowsers } from "./browser";
import { call, type State } from "./host";
import { icons } from "./icons";
import { type MenuEntry, openMenu } from "./menu";
import { saveSettings, settings } from "./settings";
import { mountUpdateSetting } from "./update";

export const isMac = navigator.platform.startsWith("Mac");
const MOD = isMac ? "⌘" : "Ctrl";

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20];

const SHORTCUTS: [string, string][] = [
  [`${MOD}+Shift+N`, "New workspace"],
  [`${MOD}+Shift+O`, "Workspace from folder"],
  [`${MOD}+Shift+T`, "New terminal tab"],
  [`${MOD}+Shift+G`, "New browser tab"],
  [`${MOD}+Shift+D / E`, "Split right / down"],
  [`${MOD}+Shift+W`, "Close tab"],
  ["Ctrl+Tab", "Next tab"],
  [`${MOD}+1 … 9`, "Switch workspace"],
  [`${MOD}+Shift+↑ / ↓`, "Previous / next workspace"],
  [`${MOD}+Shift+R`, "Rename workspace"],
  [`${MOD}+Shift+B`, "Toggle sidebar"],
  [`${MOD}+,`, "Settings"],
  [`${MOD}+Shift+C / V`, "Copy / paste"],
  [`${MOD}+click on link`, "Open in default browser"],
  ["Shift+Enter", "New line in Claude"],
];

export interface SetupStatus {
  consented: boolean;
  allowTools: boolean;
  changes: string[];
  requirements: { name: string; found: boolean; install: string }[];
}

interface Context {
  state: () => State | null;
  setFontSize: (px: number) => void;
}

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

let overlay: HTMLElement;
let ctx: Context;
let dismissed: (() => void) | null = null;
let open: "settings" | "account" | "other" | null = null;
let sectionsHtml: Record<string, string> = {};

export const dialogOpen = () => open !== null;

export function closeDialog() {
  const then = dismissed;
  dismissed = null;
  open = null;
  overlay.classList.add("hidden");
  overlay.innerHTML = "";
  suppressBrowsers(false);
  then?.();
}

function show(kind: NonNullable<typeof open>, title: string, body: string, wide = false) {
  const then = dismissed;
  dismissed = null;
  then?.();
  open = kind;
  sectionsHtml = {};
  overlay.innerHTML = `<div class="dialog${wide ? " settings" : ""}" role="dialog" aria-label="${esc(title)}">
    <div class="dialog-head"><h2>${esc(title)}</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    ${body}</div>`;
  overlay.classList.remove("hidden");
  suppressBrowsers(true);
}

/** Asks the user to confirm something. */
export function ask(title: string, text: string, ok: string, cancel = "Cancel"): Promise<boolean> {
  return new Promise((resolve) => {
    show(
      "other",
      title,
      `<p>${esc(text)}</p><div class="dialog-actions"><button class="btn" data-close-dialog>${esc(cancel)}</button><button class="btn primary" data-ok>${esc(ok)}</button></div>`,
    );
    dismissed = () => resolve(false);
    const button = overlay.querySelector<HTMLButtonElement>("[data-ok]")!;
    button.addEventListener("click", () => {
      dismissed = null;
      closeDialog();
      resolve(true);
    });
    button.focus();
  });
}

export function showError(text: string) {
  show("other", "That did not work", `<p>${esc(text)}</p><div class="dialog-actions"><button class="btn primary" data-close-dialog>OK</button></div>`);
}

function accountRows(state: State): string {
  if (!state.accounts.length) return `<p class="muted">No account yet.</p>`;
  const rows = state.accounts.map((a) => {
    const tip = `${a.id}${a.kind === "codex" ? " · Codex" : ""}${a.subscription ? ` · ${a.subscription}` : ""}`;
    return `<div class="account-row"><input class="input" data-account-rename="${esc(a.id)}" spellcheck="false" aria-label="Name of ${esc(a.id)}" value="${esc(a.name)}" title="${esc(tip)}" />
      <span><input type="checkbox" class="toggle" data-account-show="${esc(a.id)}" aria-label="Show ${esc(a.id)}" title="Show in the sidebar"${a.hidden ? "" : " checked"} /></span>
      <span><input type="checkbox" class="toggle" data-account-auto="${esc(a.id)}" aria-label="${esc(a.id)} takes over" title="Continues sessions by itself when another account reaches its limit"${a.takesOver ? " checked" : ""} /></span></div>`;
  });
  return `<div class="account-row account-head"><span></span><span>Sidebar</span><span>Takes over</span></div>${rows.join("")}`;
}

function remoteRows(state: State): string {
  const r = state.remote;
  const status = r.error ?? (r.address ? `Listening on ${r.address}` : "Off");
  return `<div class="field"><span>Allow my other devices to reach this computer over Tailscale</span>
      <input type="checkbox" class="toggle" data-remote-on aria-label="Remote access"${r.enabled ? " checked" : ""} /></div>
    <div class="field"><span class="muted">${esc(status)}</span><button type="button" class="btn" data-pair${r.address ? "" : " disabled"}>Pair a device</button></div>`;
}

export const when = (at: number) => new Date(at * 1000).toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
const presence = (online: boolean, at: number) =>
  `<span class="dot ${online ? "green" : "grey"}"></span> <span class="muted">${online ? "online" : at ? `offline, last seen ${when(at)}` : "offline"}</span>`;

function deviceRows(state: State): string {
  return state.devices
    .map(
      (d) =>
        `<div class="field device"><span>${esc(d.name)} <span class="muted">may use this computer</span> ${presence(d.online, d.lastUsed)}</span><button type="button" class="btn sm" data-revoke="${esc(d.id)}">Remove</button></div>`,
    )
    .join("");
}

function peerRows(state: State): string {
  return state.peers
    .map(
      (p) =>
        `<div class="field computer"><span title="${esc(p.error ?? "")}">${esc(p.name)} ${presence(p.online, p.lastSeen)}${p.error?.includes("update") ? ` <span class="muted">${esc(p.error)}</span>` : ""}</span><button type="button" class="btn sm" data-forget="${esc(p.id)}">Remove</button></div>`,
    )
    .join("");
}

function syncRows(state: State): string {
  const s = state.sync;
  const note = (key: string, text: string) => `<div class="sync-note"><span>${esc(key)}</span> <span class="muted">${esc(text)}</span></div>`;
  const status = !s.on ? "Off" : (s.error ?? (s.last ? `Last synced ${when(s.last)}` : "Waiting for a computer"));
  return `<div class="field"><span>Keep the agent setup like on my other computers</span>
      <input type="checkbox" class="toggle" data-sync-on aria-label="Sync setup"${s.on ? " checked" : ""} /></div>
    <p class="muted">Synced: CLAUDE.md, subagents, commands, skills, output styles, AGENTS.md and Codex skills, your MCP servers (including any keys written in them), plugins and marketplaces. Logins, prompt history, hooks and other settings stay here. Switch it on on both computers.</p>
    <div class="field"><span class="muted">${esc(status)}</span><button type="button" class="btn" data-sync-now${s.on ? "" : " disabled"}>Sync now</button></div>
    ${s.conflicts.map((c) => note(c.key, `changed on both sides, the older one is saved in ${c.saved}`)).join("")}
    ${s.skipped.map((c) => note(c.key, `not copied: ${c.reason}`)).join("")}`;
}

function setupRows(state: State): string {
  return state.settings.consented
    ? `<div class="field"><span class="muted">Hooks and tools are set up in your accounts</span><button type="button" class="btn" data-setup-remove>Remove</button></div>`
    : `<div class="field"><span class="muted">Agents cannot report to shellrunner yet</span><button type="button" class="btn" data-setup>Set up</button></div>`;
}

function section(name: string, html: string) {
  const el = overlay.querySelector<HTMLElement>(`[data-section="${name}"]`);
  if (!el || sectionsHtml[name] === html) return;
  if (el.contains(document.activeElement) && document.activeElement?.matches("input.input")) return;
  sectionsHtml[name] = html;
  el.innerHTML = html;
}

/** Brings the parts of an open settings dialog up to date. */
export function refreshDialog() {
  const state = ctx.state();
  if (open !== "settings" || !state) return;
  section("accounts", accountRows(state));
  section("remote", remoteRows(state));
  section("devices", deviceRows(state));
  section("peers", peerRows(state));
  section("sync", syncRows(state));
  section("setup", setupRows(state));
}

export function showSettings() {
  const state = ctx.state();
  if (!state) return;
  show(
    "settings",
    "Settings",
    `<div class="section-title">Terminal</div>
    <div class="field"><span>Font size</span>
      <button type="button" class="select-trigger" data-pick-font aria-haspopup="menu" aria-label="Font size"><span>${settings.fontSize} px</span>${icons.chevronDown}</button></div>
    <div class="field"><span title="New workspaces start here; empty = home folder">Start folder</span>
      <span class="input-group"><input data-start-dir spellcheck="false" aria-label="Start folder" placeholder="${esc(state.home)}" value="${esc(state.settings.startDir)}" />
      <button type="button" data-pick-start title="Choose folder">${icons.folderOpen}</button></span></div>
    <div class="field"><span>Start at login and resume agent sessions</span>
      <input type="checkbox" class="toggle" data-autostart aria-label="Start at login"${state.settings.autostart ? " checked" : ""} /></div>
    <div class="section-title">Notifications</div>
    <div class="field"><span>System notification when a terminal is done or needs an answer</span>
      <input type="checkbox" class="toggle" data-notifications aria-label="Notifications"${settings.notifications ? " checked" : ""} /></div>
    <div class="section-title">Accounts</div>
    <div data-section="accounts"></div>
    <p class="muted">When an account reaches its limit, its session continues on the account with the most room among those with "Takes over".</p>
    <div class="field"><span class="muted">Rename an account or hide it from the sidebar</span><button type="button" class="btn" data-add-account>Add account</button></div>
    <div class="section-title">Devices</div>
    <div data-section="remote"></div>
    <div data-section="devices"></div>
    <div class="section-title">Other computers</div>
    <div data-section="peers"></div>
    <div class="field"><span class="input-group"><input data-peer-link spellcheck="false" aria-label="Pairing link" placeholder="Pairing link shown on the other computer" /></span>
      <button type="button" class="btn" data-add-peer>Add computer</button></div>
    <div data-section="sync"></div>
    <div class="section-title">Agents</div>
    <div data-section="setup"></div>
    <div class="section-title">Updates</div>
    <div class="field" data-update-row><span data-update-label>shellrunner</span><button type="button" class="btn" data-update-btn>Check for updates</button></div>
    <div class="section-title">Keyboard shortcuts</div>
    <div class="shortcuts">${SHORTCUTS.map(([k, d]) => `<div class="row"><kbd class="kbd">${k}</kbd><span>${d}</span></div>`).join("")}</div>`,
    true,
  );
  refreshDialog();
  mountUpdateSetting(overlay.querySelector<HTMLElement>("[data-update-row]")!);
}

export function showAddAccount(kind: "claude" | "codex" = "claude", name = "") {
  const codex = kind === "codex";
  show(
    "account",
    "Add account",
    `<div class="field"><span>Type</span><span class="segmented">
      <button type="button" class="btn${codex ? "" : " primary"}" data-account-kind="claude">Claude Code</button>
      <button type="button" class="btn${codex ? " primary" : ""}" data-account-kind="codex">Codex</button></span></div>
    <p>${
      codex
        ? `shellrunner opens a workspace and runs <kbd class="kbd">codex login</kbd> for the new account. Codex shows its limits in the sidebar
      and takes tasks from Claude (for example images); it takes over a session only when an agent asks for it by name.`
        : `shellrunner opens a workspace for the new account and starts Claude Code there. Log in with
      <kbd class="kbd">/login</kbd> if it does not ask by itself; the limits show up in the sidebar once you are in.`
    }</p>
    <div class="field"><span>Name</span><input class="input" data-account-name spellcheck="false" aria-label="Account name" placeholder="Work" /></div>
    <p class="muted" data-account-error hidden></p>
    <div class="dialog-actions"><button class="btn" data-close-dialog>Cancel</button><button class="btn primary" data-create-account="${kind}">Add and log in</button></div>`,
  );
  const input = overlay.querySelector<HTMLInputElement>("[data-account-name]")!;
  input.value = name;
  input.focus();
}

/** What is missing and what shellrunner changes in the account folders. */
export function showSetup(status: SetupStatus, onSkip: () => void = () => {}) {
  const missing = status.requirements.filter((r) => !r.found);
  const requirements = missing.length
    ? `<div class="section-title">Missing on this computer</div>${missing
        .map(
          (r) =>
            `<div class="requirement"><span>${esc(r.name)}</span><span class="field"><kbd class="kbd">${esc(r.install)}</kbd><button class="ib sm" data-copy="${esc(r.install)}" title="Copy command">${icons.copy}</button></span></div>`,
        )
        .join("")}`
    : "";
  const changes = status.consented
    ? ""
    : `<div class="section-title">What shellrunner changes</div>
    <p>So that agents can report their state, hand over and talk to each other, shellrunner changes your account folders. Nothing is changed before you agree, and the settings can remove it again.</p>
    <ul class="changes">${status.changes.map((c) => `<li>${esc(c)}</li>`).join("")}</ul>
    <div class="field"><span>Let agents use the shellrunner tools without asking each time</span>
      <input type="checkbox" class="toggle" data-allow-tools aria-label="Allow the shellrunner tools" /></div>`;
  show(
    "other",
    "Set up shellrunner",
    `${requirements}${changes}
    <div class="dialog-actions"><button class="btn" data-close-dialog>${status.consented ? "Close" : "Not now"}</button>${
      status.consented ? "" : `<button class="btn primary" data-consent>Apply changes</button>`
    }</div>`,
    true,
  );
  dismissed = onSkip;
}

async function showPairing() {
  const p = await call<{ address: string; url: string; qr: string }>("remote.pair");
  show(
    "other",
    "Pair a device",
    `<p>Scan this code with the shellrunner app on your iPhone, or paste the link on another computer under "Other computers". It works once and expires after 5 minutes.</p>
    <div class="qr">${p.qr}</div>
    <p class="muted">${esc(p.address)}</p>
    <div class="field"><span class="input-group"><input readonly aria-label="Pairing link to copy" value="${esc(p.url)}" /></span>
      <button type="button" class="btn" data-copy="${esc(p.url)}">Copy link</button></div>
    <div class="dialog-actions"><button class="btn primary" data-close-dialog>Done</button></div>`,
  );
}

async function createAccount(kind: string) {
  const input = overlay.querySelector<HTMLInputElement>("[data-account-name]")!;
  const error = overlay.querySelector<HTMLElement>("[data-account-error]")!;
  const name = input.value.trim();
  if (!name) return input.focus();
  try {
    const made = await call<{ workspace: string; tab: string }>("account.add", { name, kind });
    closeDialog();
    window.dispatchEvent(new CustomEvent("shellrunner:show", { detail: made }));
  } catch (e) {
    error.textContent = String(e);
    error.hidden = false;
  }
}

async function pickStartDir() {
  const dir = await openDialog({ directory: true, multiple: false, title: "Start folder for new workspaces" });
  if (typeof dir !== "string") return;
  const input = overlay.querySelector<HTMLInputElement>("[data-start-dir]");
  if (input) input.value = dir;
  await call("settings.set", { startDir: dir });
}

function pickFont(trigger: HTMLElement) {
  const r = trigger.getBoundingClientRect();
  openMenu(
    FONT_SIZES.map<MenuEntry>((n) => ({
      text: `${n} px`,
      selected: n === settings.fontSize,
      action: () => {
        ctx.setFontSize(n);
        trigger.querySelector("span")!.textContent = `${n} px`;
      },
    })),
    { x: r.left, y: r.bottom + 4, width: r.width },
  );
}

function clicked(e: MouseEvent) {
  const t = e.target as HTMLElement;
  const hit = (sel: string) => t.closest<HTMLElement>(sel);
  if (t === overlay || hit("[data-close-dialog]")) return closeDialog();
  const kind = hit("[data-account-kind]");
  if (kind) return showAddAccount(kind.dataset.accountKind as "claude" | "codex", overlay.querySelector<HTMLInputElement>("[data-account-name]")?.value);
  const create = hit("[data-create-account]");
  if (create) return void createAccount(create.dataset.createAccount!);
  if (hit("[data-add-account]")) return showAddAccount();
  const font = hit("[data-pick-font]");
  if (font) {
    e.preventDefault();
    return pickFont(font);
  }
  if (hit("[data-pick-start]")) return void pickStartDir();
  if (hit("[data-pair]")) return void showPairing().catch((err) => showError(String(err)));
  const copy = hit("[data-copy]");
  if (copy) return void writeText(copy.dataset.copy!);
  const revoke = hit("[data-revoke]");
  if (revoke) return void call("remote.revoke", { device: revoke.dataset.revoke });
  if (hit("[data-sync-now]")) return void call("sync.now").catch((err) => showError(String(err)));
  const forget = hit("[data-forget]");
  if (forget) return void call("peer.remove", { peer: forget.dataset.forget });
  if (hit("[data-add-peer]")) {
    const input = overlay.querySelector<HTMLInputElement>("[data-peer-link]")!;
    return void call("peer.add", { link: input.value })
      .then(() => (input.value = ""))
      .catch((err) => showError(String(err)));
  }
  if (hit("[data-consent]")) {
    const allowTools = !!overlay.querySelector<HTMLInputElement>("[data-allow-tools]")?.checked;
    dismissed = null;
    closeDialog();
    return void call("setup.consent", { allowTools }).catch((err) => showError(String(err)));
  }
  if (hit("[data-setup]")) return void call<SetupStatus>("setup.status").then((s) => showSetup(s));
  if (hit("[data-setup-remove]")) return void call("setup.remove").catch((err) => showError(String(err)));
}

function changed(e: Event) {
  const el = e.target as HTMLInputElement;
  const d = el.dataset;
  if (d.notifications !== undefined) {
    settings.notifications = el.checked;
    saveSettings();
  }
  if (d.autostart !== undefined) call("settings.set", { autostart: el.checked });
  if (d.startDir !== undefined) call("settings.set", { startDir: el.value });
  if (d.remoteOn !== undefined) call("remote.enable", { on: el.checked });
  if (d.syncOn !== undefined) call("sync.enable", { on: el.checked });
  if (d.accountRename) call("account.set", { account: d.accountRename, name: el.value.trim() });
  if (d.accountShow) call("account.set", { account: d.accountShow, hidden: !el.checked });
  if (d.accountAuto) call("account.set", { account: d.accountAuto, takesOver: el.checked });
}

export function initDialogs(el: HTMLElement, context: Context) {
  overlay = el;
  ctx = context;
  overlay.addEventListener("click", clicked);
  overlay.addEventListener("change", changed);
  overlay.addEventListener("keydown", (e) => {
    const t = e.target as HTMLElement;
    if (e.key !== "Enter") return;
    if (t.matches("[data-account-name]")) createAccount(overlay.querySelector<HTMLElement>("[data-create-account]")!.dataset.createAccount!);
    else if (t.matches("input.input")) t.blur();
  });
}
