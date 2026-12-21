// Made-up data only: the pictures end up in a public repository. Types: src/domain/types.ts
const now = Date.now() / 1000;
const inHours = (h) => new Date(Date.now() + h * 3_600_000).toISOString();
const APP = "example/example-app";
const SITE = "example/website";

/** A workspace with one terminal; `more` names further tabs. Its tab ids are p<id>, p<id>-1, … */
function ws(id, name, { by, tabs: more = [], agent = "claude", ...extra } = {}) {
  const at = id.startsWith("@") ? id.split("/") : null;
  const tab = at ? `${at[0]}/p${at[1]}` : `p${id}`;
  const ids = [tab, ...more.map((_, i) => `${tab}-${i + 1}`)];
  const w = { id, name, parent: by?.id ?? null, startedBy: by?.name ?? null, pinned: false, account: "personal", waiting: 0, busy: false, repos: [APP], used: now - 240, task: null, root: { type: "pane", id: `n${id}`, tabs: ids, active: tab }, ...extra };
  ids.forEach((t, i) => {
    const label = i ? more[i - 1] : name;
    tabs[t] = { kind: "term", name: null, label, cwd: "C:\\code\\example-app", repo: w.repos[0] ?? null, url: "", agent: i ? null : agent, status: null, busy: !i && w.busy, waiting: !i && w.waiting > 0, account: w.account, size: null, ...(at && { peer: at[0].slice(1) }) };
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

const account = (id, name, extra = {}) => ({ id, name, kind: "claude", isDefault: false, subscription: "max", hidden: false, takesOver: true, forecast: null, ...extra });
const usage = (five, seven) => ({ fiveHour: { utilization: five, resetsAt: inHours(2.4) }, sevenDay: { utilization: seven, resetsAt: inHours(70) }, monthly: null, plan: null, fetchedAt: now - 30, error: null, loading: false });

export const state = {
  workspaces,
  tabs,
  detached: [],
  accounts: [account("personal", "Personal", { isDefault: true }), account("work", "Work")],
  usage: { personal: usage(34, 21), work: usage(12, 48) },
  forecast: null,
  remote: { enabled: false, address: null, error: null },
  settings: { startDir: "C:\\code", autostart: true, consented: true, agentsFromOthers: true, awake: false, leanMcp: false, sharedMcp: [], mainAccount: "personal", reserve: 25 },
  // One entry shows the task list, for example: { id: "t1", title: "Translate the menu", project: "example-app", state: "working", model: "opus", effort: "medium", question: null, result: null, link: null, tab: null, conversation: false, note: null, error: null, changed: now }
  tasks: [],
  calls: [],
  home: "C:\\Users\\example",
  computer: "PC",
  peers: [{ id: "mac", name: "MacBook", online: true, windows: false, lastSeen: now, error: null, workspaces: theirs }],
  members: [
    { id: "self", name: "PC", kind: "computer", address: "", online: true, lastSeen: now, error: null },
    { id: "mac", name: "MacBook", kind: "computer", address: "", online: true, lastSeen: now, error: null },
  ],
  sync: { auto: false, last: null, error: null, conflicts: [], skipped: [] },
};

/** Where the user is. */
export const place = { sidebarHidden: false, sidebarWidth: 270, active: "w1", focused: {}, collapsed: [] };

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

/** Answers of the host by method, where `null` is not enough. */
const setup = { consented: true, allowTools: true, missing: [], desktop: { found: false, added: false, state: "absent", reason: null, confirmed: false, disconnected: false, switchGone: false }, changes: [], requirements: [] };
export const answers = {
  "setup.status": setup,
  "desktop.status": setup.desktop,
  "background.status": { error: null, host: { version: "0.0.0", pid: 1200, since: now - 7200, terminals: 12, agents: 4, stays: null }, keeper: { version: "0.0.0", pid: 1100, since: now - 7200, terminals: [] } },
  "host.info": { agents: [], terminals: 0 },
  "tailscale.status": { state: "ready", install: "" },
  "mcp.servers": [],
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
    await page.getByRole("button", { name: "Settings" }).click();
    await page.getByRole("dialog").waitFor();
  },
  tasks: async (page) => {
    await page.evaluate(() => {
      const task = (id, title, state, extra) => ({ id, title, project: "example-app", state, model: "opus", effort: "medium", question: null, result: null, link: null, tab: null, conversation: false, note: null, error: null, changed: Date.now() / 1000, ...extra });
      window.__state({
        tasks: [
          task("t1", "Smaller icons", "needs you", { question: { text: "Keep the old icons for printed pages?", options: ["Keep", "Replace"], kind: "choice" } }),
          task("t2", "Translate the menu", "working"),
          task("t3", "Sort the imports", "done", { result: { summary: "All imports are sorted.", decided: "", verified: "Build and tests pass." } }),
        ],
      });
    });
  },
};
