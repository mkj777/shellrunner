// Types: src/domain/types.ts
import { bundle } from "../models.mjs";

const now = Date.now() / 1000;
const inHours = (h) => new Date(Date.now() + h * 3_600_000).toISOString();
const APP = "example/example-app";
const SITE = "example/website";

/** A workspace with one terminal; `tabs` names further ones. Its tab ids are p<id>, p<id>-1, … */
export function ws(id, name, { by, tabs: more = [], agent = "claude", ...extra } = {}) {
  const at = id.startsWith("@") ? id.split("/") : null;
  const tab = at ? `${at[0]}/p${at[1]}` : `p${id}`;
  const ids = [tab, ...more.map((_, i) => `${tab}-${i + 1}`)];
  const w = { id, name, parent: by?.id ?? null, startedBy: by?.name ?? null, opened: !!by, pinned: false, waiting: 0, busy: false, repos: [APP], used: now - 240, task: null, root: { type: "pane", id: `n${id}`, tabs: ids, active: tab }, ...extra };
  ids.forEach((t, i) => {
    const label = i ? more[i - 1] : name;
    tabs[t] = { kind: "term", name: null, label, cwd: "C:\\code\\example-app", repo: w.repos[0] ?? null, url: "", agent: i ? null : agent, status: null, busy: !i && w.busy, waiting: !i && w.waiting > 0, account: "personal", size: null, ...(at && { peer: at[0].slice(1) }) };
  });
  return w;
}
const tabs = {};

const lead = ws("w1", "Plan the release", { busy: true, tabs: ["Dev server", "PowerShell"] });
const move = ws("w4", "Move the settings", { by: lead, busy: true });
const workspaces = [
  ws("w0", "Notes", { pinned: true, repos: [], used: now - 7200, agent: null }),
  lead,
  ws("w2", "Login page forgets the chosen language", { by: lead, busy: true }),
  ws("w3", "Smaller icons", { by: lead, waiting: 1 }),
  move,
  ws("w5", "Write tests for the move", { by: move, repos: [SITE] }),
  ws("w7", "Update the guide", { by: lead }),
  ws("w8", "Read the logs", { by: lead, used: now - 200_000 }),
  ws("w9", "website", { repos: [SITE], waiting: 2 }),
  ws("wa", "Fix the footer", { by: { name: "Review" }, repos: [SITE], used: now - 3600 }),
];
const build = ws("@mac/w1", "Build the app");
const theirs = [build, ws("@mac/w2", "Check the build", { by: build, busy: true })];

export const account = (id, name, extra = {}) => ({ id, name, kind: "claude", isDefault: false, subscription: "max", hidden: false, takesOver: true, forecast: null, ...extra });
export const usage = (five, seven) => ({ fiveHour: { utilization: five, resetsAt: inHours(2.4) }, sevenDay: { utilization: seven, resetsAt: inHours(70) }, monthly: null, plan: null, fetchedAt: Date.now() - 30_000, expired: false, loading: false });

export const state = {
  workspaces,
  tabs,
  accounts: [account("personal", "Personal", { isDefault: true }), account("work", "Work")],
  usage: { personal: usage(34, 21), work: usage(12, 48) },
  forecast: null,
  remote: { enabled: false, address: null, error: null },
  settings: { startDir: "C:\\code", autostart: true, consented: true, agentsFromOthers: true, awake: false, leanMcp: false, sharedMcp: [], mainAccount: "personal", cpuLimit: 12, cpuAll: 16, checkWatch: true, startIssues: 0, chatView: false },
  tasks: [],
  calls: [],
  home: "C:\\Users\\example",
  computer: "PC",
  system: "Windows",
  peers: [{ id: "mac", name: "MacBook", system: "macOS", online: true, windows: false, lastSeen: now, error: null, workspaces: theirs }],
  members: [
    { id: "self", name: "PC", kind: "computer", address: "", online: true, lastSeen: now, error: null },
    { id: "mac", name: "MacBook", kind: "computer", address: "", online: true, lastSeen: now, error: null },
  ],
  sync: { auto: false, last: null, error: null, conflicts: [], skipped: [] },
};

/** Where the user is. */
export const place = { sidebarWidth: 270, active: "w1", focused: {}, collapsed: [] };

const lime = (t) => `\x1b[92m${t}\x1b[0m`;
const dim = (t) => `\x1b[90m${t}\x1b[0m`;
const bold = (t) => `\x1b[1m${t}\x1b[0m`;
/** What each terminal shows, by tab id; `*` is for all others. */
export const screens = {
  pw1: [
    dim("PS C:\\code\\example-app>") + " claude",
    "",
    `${dim(">")} Plan the release of version 2.0 and hand out what is still open.`,
    "",
    `${lime("●")} I looked through the open issues. Six are left for 2.0:`,
    "",
    `  ${bold("Issue")}                                        ${bold("State")}`,
    "  Login page forgets the chosen language       working",
    "  Smaller icons                                has a question",
    "  Move the settings                            working",
    "  Write tests for the move                     finished",
    "  Update the guide                             finished",
    "  Read the logs                                finished",
    "",
    `${lime("●")} I started one agent for each. ${bold("Smaller icons")} asks whether the old`,
    "  icons should stay for the printed pages.",
    "",
    `${lime("●")} Read(CHANGELOG.md)`,
    dim("  └ 48 lines"),
    "",
    `${lime("●")} Update(CHANGELOG.md)`,
    dim("  └ Added 3 lines"),
    "    12 \x1b[32m+ ## 2.0\x1b[0m",
    "    13 \x1b[32m+ - The login page keeps the chosen language\x1b[0m",
    "    14 \x1b[32m+ - Settings have their own page\x1b[0m",
    "",
    `\x1b[33m✻\x1b[0m Waiting for the agents …`,
    "",
    dim("─".repeat(80)),
    "> ",
  ].join("\r\n"),
  "*": dim("C:\\code\\example-app>") + " ",
};

const setup = { consented: true, allowTools: true, missing: [], desktop: { found: false, added: false, state: "absent", reason: null, confirmed: false, disconnected: false, switchGone: false }, changes: [], requirements: [] };
const here = Object.keys(tabs).filter((tab) => !tab.startsWith("@"));
const GB = 1024 ** 3;
const need = (id, cpu, gb) => ({ id, cpu, memory: gb * GB });
/** The model overview for the given accounts; `runs` names those a model runs on, or says why on none. */
export function modelGuide(runs, own = {}) {
  const { updated, tasks, models, providers, sources } = bundle();
  const told = (ids) => ids.map((id) => sources[id]);
  const pick = ({ model, effort }, mine = false) => {
    const { name, provider } = models.find((m) => m.id === model);
    const on = runs(model, provider);
    const accounts = Array.isArray(on) ? on : [];
    return { model, name, provider, effort, accounts, free: accounts, blocked: Array.isArray(on) ? null : on, own: mine };
  };
  const row = (id, task, mine) => ({
    id,
    name: task?.name ?? mine.name,
    why: task?.why ?? "",
    sources: told(task?.sources ?? []),
    picks: [...(mine ? [pick(mine, true)] : []), ...(task?.picks ?? []).filter((p) => p.model !== mine?.model).map((p) => pick(p))],
    own: mine ?? null,
    added: !task,
    lost: null,
  });
  return {
    updated,
    old: false,
    checked: now,
    error: null,
    loading: false,
    tasks: [...tasks.map((t) => row(t.id, t, own[t.id])), ...Object.entries(own).filter(([id]) => !tasks.some((t) => t.id === id)).map(([id, mine]) => row(id, null, mine))],
    models: models.map((m) => ({ ...m, sources: told(m.sources), blocked: pick({ model: m.id }).blocked })),
    providers: Object.entries(providers).map(([id, p]) => ({ id, ...p, sources: told(p.sources) })),
  };
}

/** Answers of the host by method, where `null` is not enough. */
export const answers = {
  "setup.status": setup,
  "desktop.status": setup.desktop,
  "background.status": { error: null, host: { version: "0.0.0", pid: 1200, since: now - 7200, terminals: here.length, agents: 4, stays: null }, keeper: { version: "0.0.0", pid: 1100, since: now - 7200, terminals: here } },
  "host.info": { agents: [], terminals: 0 },
  "tailscale.status": { state: "ready", install: "" },
  "mcp.servers": [],
  "models.get": modelGuide((_, provider) => (provider === "claude" ? ["Personal", "Work"] : `No ${provider === "codex" ? "Codex" : "Antigravity"} account here`)),
  "load.get": {
    cpu: 34,
    memory: { used: 19.4 * GB, total: 32 * GB },
    disk: { name: "C:", free: 212 * GB, total: 931 * GB },
    terminals: { cpu: 21, memory: 8.2 * GB, workspaces: [need("w1", 12, 3.1), need("w2", 6, 2.4), need("w4", 2, 1.6), need("w9", 0, 0.6)] },
  },
  "recent.list": { entries: [{ path: "C:\\code\\example-app", name: "example-app", kind: "github", repo: APP, lastUsed: now }] },
};

/** One picture each; the function brings the window there first (a Playwright page). */
export const shots = {
  window: null,
  drag: async (page) => {
    const from = await page.locator('[data-ws="w1"]').boundingBox();
    const to = await page.locator('[data-ws="wa"]').boundingBox();
    await page.mouse.move(from.x + 60, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x + 60, to.y + 4, { steps: 8 });
  },
  settings: async (page) => {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("dialog").waitFor();
  },
};
