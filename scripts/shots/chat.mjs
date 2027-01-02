// The chat view with made-up projects: pnpm shots --data scripts/shots/chat.mjs
const now = Date.now() / 1000;
const at = (minutesAgo) => new Date(Date.now() - minutesAgo * 60_000).toISOString();
const user = (minutes, text) => ({ role: "user", text, detail: null, at: at(minutes) });
const agent = (minutes, text) => ({ role: "agent", text, detail: null, at: at(minutes) });
const tool = (minutes, does, target, more = {}) => ({ role: "tool", text: `${does} ${target}`, detail: null, does, target, at: at(minutes), ...more });

const APP = "C:\\code\\example-app";
const SITE = "C:\\code\\website";
const PHONE = "C:\\code\\mobile-app";

const claude = (more = {}) => ({ provider: "claude", model: "claude-opus-5-6", effort: "high", mode: "auto", modes: ["auto", "edits", "plan", "manual", "full"], waits: false, ...more });

const picture = (title, tone) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="640"><rect width="1200" height="640" fill="#f6f5f1"/><rect width="1200" height="72" fill="#23262d"/><text x="40" y="47" fill="#fff" font-family="sans-serif" font-size="26">${title}</text><rect x="40" y="112" width="520" height="56" rx="10" fill="#fff" stroke="#cfcbc0"/><text x="64" y="148" fill="#8a857a" font-family="sans-serif" font-size="22">Search orders</text>${[0, 1, 2, 3].map((i) => `<rect x="40" y="${200 + i * 98}" width="1120" height="78" rx="10" fill="#fff" stroke="#e3dfd5"/><circle cx="84" cy="${239 + i * 98}" r="16" fill="${tone}"/><rect x="124" y="${226 + i * 98}" width="${360 - i * 40}" height="12" rx="6" fill="#4b4f58"/><rect x="124" y="${248 + i * 98}" width="${240 + i * 30}" height="10" rx="5" fill="#b9b5aa"/>`).join("")}</svg>`)}`;

const pull = (repo, number, title, more) => ({ url: `https://github.com/example/${repo}/pull/${number}`, number, title, repository: `example/${repo}`, draft: true, head: `a${number}f3c9`, branch: `task/${title.toLowerCase().replaceAll(" ", "-")}`, added: 84, removed: 21, autoMerge: false, conflict: false, checks: "", updated: now - 900, needs: null, at: null, status: "look", ...more });
const task = (key, repo, title, more) => ({ key, title, repository: repo && `example/${repo}`, state: "working", model: "Opus 5.6", question: null, result: null, link: null, note: null, issues: [], waits: false, branch: null, autopilot: false, changed: now - 1200, tab: null, ...more });
const issue = (repo, number, title, labels, more) => ({ repo: `example/${repo}`, number, url: `https://github.com/example/${repo}/issues/${number}`, title, updated: now - number * 300, labels, blockedBy: [], writes: true, pr: null, ...more });

function someWork() {
  const search = pull("example-app", 42, "Add a search to the order list", { added: 212, removed: 34 });
  const language = pull("example-app", 41, "Keep the chosen language after a reload", { draft: false, autoMerge: true, checks: "running", status: "checking", updated: now - 300 });
  const camera = pull("mobile-app", 18, "Scan receipts with the camera", { draft: false, checks: "failed", status: "fix", needs: { kind: "fix", text: "The iOS build fails twice at the same step." }, at: { computer: "MacBook", system: "macOS" } });
  return {
    tasks: [
      task("T12", "example-app", "Add a search to the order list", { link: search.url, waits: true, branch: search.branch, state: "done", issues: [31], changed: now - 900, result: { summary: "The order list has a search field. It looks at the number, the customer and the city while one types.", decided: "The search ignores accents.", verified: "Tried with 2,000 made-up orders, tests added." } }),
      task("T13", "example-app", "Keep the chosen language after a reload", { link: language.url, waits: true, branch: language.branch, state: "done", autopilot: true, changed: now - 300, result: { summary: "The choice is kept in the browser." } }),
      task("T14", "example-app", "Choose how long invoices are kept", { state: "needs you", changed: now - 240, question: { text: "How long should old invoices stay in the list before they move to the archive?", options: ["Two years", "Ten years", "For ever"] } }),
      task("T15", "website", "Write the release notes page", { changed: now - 2400, text: "A page that lists what is new in each version." }),
      task("T16", "mobile-app", "Scan receipts with the camera", { link: camera.url, waits: true, branch: camera.branch, state: "done", computer: "MacBook", system: "macOS", changed: now - 4000, result: { summary: "Receipts can be scanned and cropped." } }),
      task("T17", "", "Compare the two internet offers", { main: true, state: "done", unread: true, changed: now - 600, result: { summary: "The fibre offer is 6 € cheaper a month from the second year on and has no minimum term.\n\nThe first year costs about the same with both." } }),
      task("T18", "", "Sort the travel receipts by month", { main: true, changed: now - 200, text: "Read the receipts in the folder Travel, sort them by month and write the sums into a table." }),
    ],
    pulls: [search, language, camera],
    merged: [{ url: "https://github.com/example/example-app/pull/39", number: 39, title: "Show the order total in the list", repository: "example/example-app", merged: now - 20_000, added: 40, removed: 12 }],
    issues: [
      issue("example-app", 31, "Find an order by customer or city", ["start"], { pr: { number: 42, url: search.url } }),
      issue("example-app", 44, "Print several invoices at once", ["autopilot", "start"]),
      issue("example-app", 45, "Remind me of unpaid invoices", [], { blockedBy: ["#44"] }),
      issue("example-app", 46, "Dark colors for the order list", []),
      issue("website", 12, "Show the prices without tax", ["effort:high"]),
    ],
    login: "example",
    at: now - 40,
    error: null,
  };
}

const details = {
  url: "https://github.com/example/example-app/pull/42",
  head: "a42f3c9",
  draft: true,
  state: "open",
  base: "main",
  files: 6,
  text: "",
  checks: [
    { name: "check", state: "passed", seconds: 96 },
    { name: "e2e", state: "passed", seconds: 171 },
  ],
  pictures: [picture("Orders", "#7aa35a"), picture("Orders, before", "#b9b5aa")],
  closes: [{ number: 31, url: "https://github.com/example/example-app/issues/31" }],
};

export default function change(data) {
  const { state } = data;
  state.settings.chatView = true;
  state.peers = [];
  state.members = [];
  state.accounts = [data.account("personal", "Personal", { isDefault: true }), data.account("work", "Work"), { ...data.account("codex", "Codex"), kind: "codex" }, { ...data.account("antigravity", "Antigravity"), kind: "antigravity" }];
  state.usage = { personal: data.usage(34, 21), work: data.usage(12, 48), codex: data.usage(8, 15), antigravity: data.usage(61, 33) };
  state.tabs = {};
  state.workspaces = [];
  data.chats = {};

  const chat = (id, name, more) => {
    const { look, role, scope, project = null, runs = claude(), items = [], tokens = 24_000, busy = false, used = 300, calls, question = null, ...rest } = more;
    state.workspaces.push(data.ws(id, name, { busy }));
    state.tabs[`p${id}`] = { kind: "term", name: null, label: name, cwd: project ?? "C:\\code", repo: null, url: "", agent: runs.provider, status: question || calls ? "asking" : busy ? "working" : "idle", busy, waiting: !!question || !!calls, account: "personal", size: null, context: { tokens } };
    data.chats[`p${id}`] = { tab: `p${id}`, items, question, busy, sending: [], runs, branch: project ? "main" : null, hangs: null };
    const companion = { id: `c-${id}`, name, role, scope, shape: look[0], color: look[1], main: false, project, tab: `p${id}`, used: now - used, ...rest };
    state.companions.push(companion);
    return companion;
  };
  state.companions = [];

  chat("c1", "Mika", {
    look: ["dome", "#e8c26a"],
    role: "Works on example-app",
    scope: "The project example-app",
    project: APP,
    tokens: 62_000,
    items: [
      user(26, "The login page forgets the chosen language after a reload. Can you look into it?"),
      tool(25, "read", `${APP}\\src\\login\\Login.tsx`),
      tool(25, "read", `${APP}\\src\\i18n\\language.ts`),
      tool(24, "run", "pnpm test login"),
      agent(24, "Found it. The language is read from the address only, so a reload without `?lang=` falls back to English.\n\nI keep the choice in the browser and read it first:"),
      tool(23, "edit", `${APP}\\src\\i18n\\language.ts`, {
        diff: {
          file: `${APP}\\src\\i18n\\language.ts`,
          added: 4,
          removed: 1,
          lines: [" export function startLanguage(): Language {", "-  return fromAddress() ?? \"en\";", "+  return fromAddress() ?? remembered() ?? \"en\";", " }", "+", "+const remembered = () =>", "+  known(localStorage.getItem(\"language\"));"],
        },
      }),
      tool(22, "run", "pnpm test login"),
      agent(22, "The choice now survives a reload, and the login tests pass.\n\n- **Still open:** the printed pages use their own language setting\n- The change is not committed yet"),
      user(3, "Good. Should the printed pages follow the same choice?"),
    ],
    question: {
      text: "How should shellrunner build this?",
      choices: [
        { key: "1", label: "Quick, one pull request", detail: "One lean task, recommended", selected: true },
        { key: "2", label: "Quick, no pull request", detail: "Right here in this folder", selected: false },
        { key: "3", label: "Normal", detail: "An issue first, then a pull request", selected: false },
      ],
    },
  });
  chat("c2", "Juno", { look: ["cuboid", "#7cb7ff"], role: "Works on website", scope: "The project website", project: SITE, busy: true, used: 60 });
  chat("c3", "Pixel", { look: ["clover", "#f29379"], role: "Works on mobile-app", scope: "The project mobile-app", project: PHONE, runs: claude({ provider: "codex", model: "gpt-6.2-sol", effort: "medium", mode: "workspace", modes: ["workspace", "suggest", "full"] }), used: 900 });
  chat("c4", "Nora", {
    look: ["droplet", "#66d9b3"],
    role: "General help",
    scope: "Questions and work outside a project",
    used: 4000,
    tokens: 131_000,
    items: [user(70, "Compare the three phone plans in this table for me."), agent(69, "| Plan | Data | Price |\n|---|---|---|\n| Small | 10 GB | 9 € |\n| Medium | 40 GB | 15 € |\n| Large | unlimited | 29 € |\n\n**Medium** fits best: you used 22 GB a month on average.")],
  });
  chat("c5", "Finn", { look: ["ears", "#b89aff"], role: "General help", scope: "Questions and work outside a project", used: 90_000 });

  const repos = { [APP]: "example/example-app", [SITE]: "example/website", [PHONE]: "example/mobile-app" };
  for (const c of state.companions) if (c.project) c.repo = state.tabs[c.tab].repo = repos[c.project];
  chat("main", "Kora", {
    look: ["dome", "#b89aff"],
    role: "Personal coordinator",
    scope: "General and cross-project planning",
    main: true,
    tokens: 12_000,
    used: 30,
    items: [
      user(24, "Which of the two internet offers is better for me? The papers are in Downloads."),
      tool(24, "other", "start_task", { hands: "Compare the two internet offers" }),
      agent(24, "I handed that to an agent of its own. You find the report here once it is done."),
      user(4, "And sort my travel receipts by month."),
      tool(4, "other", "start_task", { hands: "Sort the travel receipts by month" }),
      agent(3, "An agent is on it. The sums go into a table in the same folder."),
    ],
  });
  state.voiceless = [];
  data.answers["work.get"] = someWork();
  data.answers["work.look"] = details;

  state.calls = [];
  data.answers["recent.list"] = {
    entries: [APP, SITE, PHONE].map((path, i) => ({ path, name: path.split("\\").at(-1), kind: "github", repo: `example/${path.split("\\").at(-1)}`, lastUsed: now - i * 4000 })),
    nearby: ["design-system", "notes-export"].map((name) => ({ path: `C:\\code\\${name}`, name, kind: "git", repo: null, lastUsed: 0 })),
  };
  data.chatPlace = { dock: [APP, SITE, PHONE], shown: "c-c1", project: APP, drafts: {} };

  const open = (page, name) => page.getByRole("button", { name }).first().click();
  const talks = (page, id, does, since = 0) => page.evaluate((tabs) => window.__state({ tabs }), { ...state.tabs, [id]: { ...state.tabs[id], voice: { does, since } } });
  const everywhere = (page) => page.getByRole("group", { name: "Which projects" }).getByRole("button").last().click();
  const sheet = async (page) => {
    await page.getByRole("button", { name: /^Open the chat with Kora/ }).click();
    await page.getByRole("dialog").waitFor();
  };
  data.shots = {
    chat: null,
    permission: async (page) => {
      await page.evaluate(() => window.__state({ calls: [{ id: "k1", tab: "pc3", kind: "ask", tool: "Bash", about: "Installs the package for the camera", call: "pnpm add expo-camera", reason: "", cut: false, at: Date.now() / 1000 }] }));
      await open(page, /mobile-app/);
    },
    modes: async (page) => {
      await page.getByRole("button", { name: /^Permission mode/ }).click();
    },
    model: async (page) => {
      await page.getByRole("button", { name: /^Model and effort/ }).click();
    },
    "long-chat": async (page) => {
      await open(page, /Nora/);
    },
    "quick-start": async (page) => {
      await page.keyboard.press("Control+k");
      await page.getByRole("dialog").waitFor();
    },
    identity: async (page) => {
      await page.getByRole("button", { name: /Identity/ }).click();
      await page.getByRole("dialog").waitFor();
    },
    tasks: async (page) => {
      await page.getByRole("button", { name: "All" }).click();
      await everywhere(page);
    },
    "pull-requests": async (page) => {
      await page.getByRole("button", { name: /^Pull requests/ }).click();
      await everywhere(page);
    },
    issues: async (page) => {
      await page.getByRole("button", { name: /^Issues/ }).click();
    },
    inspector: async (page) => {
      await page.getByRole("button", { name: /^Pull requests/ }).click();
      await page.getByText("Add a search to the order list").last().click();
      await page.getByRole("dialog").waitFor();
    },
    question: async (page) => {
      await page.getByRole("button", { name: "Inspect" }).click();
      await page.getByRole("dialog").waitFor();
    },
    "since-last-visit": async (page) => {
      await page.evaluate((left) => localStorage.setItem("shellrunner.work.v1", JSON.stringify({ visit: { active: Date.now() / 1000, left } })), now - 6 * 3600);
      await page.reload();
      await page.getByRole("button", { name: "Since last visit" }).click();
    },
    "choose-main": async (page) => {
      await page.evaluate((companions) => window.__state({ companions }), state.companions.filter((c) => !c.main));
      await page.getByRole("button", { name: "Petal" }).click();
    },
    main: sheet,
    "main-tasks": async (page) => {
      await sheet(page);
      await page.getByRole("tab", { name: /^Delegated/ }).click();
    },
    "main-talks": async (page) => {
      await talks(page, "pmain", "listening");
    },
    "main-talks-sheet": async (page) => {
      await talks(page, "pmain", "speaking");
      await sheet(page);
    },
    "chat-talks": async (page) => {
      await talks(page, "pc2", "listening");
    },
    limits: async (page) => {
      await page.locator(".limits-wrap button").first().click();
    },
    "view-mode": async (page) => {
      await page.keyboard.press("Control+,");
      await page.getByRole("dialog").waitFor();
    },
  };
}
