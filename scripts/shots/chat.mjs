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

  state.calls = [];
  data.answers["recent.list"] = {
    entries: [APP, SITE, PHONE].map((path, i) => ({ path, name: path.split("\\").at(-1), kind: "github", repo: `example/${path.split("\\").at(-1)}`, lastUsed: now - i * 4000 })),
    nearby: ["design-system", "notes-export"].map((name) => ({ path: `C:\\code\\${name}`, name, kind: "git", repo: null, lastUsed: 0 })),
  };
  data.chatPlace = { dock: [APP, SITE, PHONE], shown: "c-c1", project: APP, drafts: {} };

  const open = (page, name) => page.getByRole("button", { name }).first().click();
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
    limits: async (page) => {
      await page.locator(".limits-wrap button").first().click();
    },
    "view-mode": async (page) => {
      await page.keyboard.press("Control+,");
      await page.getByRole("dialog").waitFor();
    },
  };
}
