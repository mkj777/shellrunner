const APP = "example/example-app";
const SITE = "example/website";
const pr = (number, draft = true, checks = null) => ({ number, url: `https://github.com/example/example-app/pull/${number}`, draft, checks });

/** What waits for the user in the sidebar: nothing, little and much, without an answer of GitHub, and on a narrow sidebar. */
export default function change(data) {
  const { ws, state } = data;
  const now = Date.now() / 1000;
  const need = (kind, hours, text = "") => ({ kind, text, since: now - hours * 3600 });
  const review = { name: "Review" };
  const left = (number, title, project, needs) => ({ number, title, project, url: `https://github.com/${project}/pull/${number}`, draft: needs.kind === "look", needs });

  /** `ws` writes the tabs into one shared object, so each amount keeps its own copy. */
  const scene = (amount) => {
    const [some, many] = [amount !== "none", amount === "many"];
    const lead = ws("w1", "Plan the release", { busy: true });
    const task = (id, name, flow, needs, extra = {}) => ws(id, name, { by: lead, flow, needs: needs || null, busy: !needs, ...extra });
    const workspaces = [
      ws("w0", "Notes", { pinned: true, repos: [], agent: null }),
      lead,
      ws("w8", "Read the logs", { by: lead }),
      ws("w9", "website", { repos: [SITE] }),
      task("w3", "New start page", "review", some && need("look", 0.2), { pullRequest: pr(214) }),
      task("w4", "Move the settings", "review", null, { pullRequest: pr(216) }),
      task("w6", "Smaller icons", "review", many && need("question", 0.4, "Should the old icons stay for printed pages?"), { waiting: many ? 1 : 0 }),
      task("wb", "Price table for phones", "review", many && need("look", 5), { by: review, repos: [SITE], pullRequest: pr(188) }),
      task("w2", "Login page forgets the language", "auto", null),
      task("w5", "Tests for the export", "auto", null, { pullRequest: pr(209, false, { state: "running" }) }),
      task("wd", "Rename the exports", "auto", null, { busy: false, pullRequest: { ...pr(212, false, { state: "passed" }), waitsFor: { number: 209, url: "", files: ["src/export.ts", "src/menu.ts"] } } }),
      task("w7", "Speed up the search", "auto", many && need("fix", 1, "Still not green after two tries to fix it."), { pullRequest: pr(203, false, many ? { state: "failed", failed: ["check"] } : { state: "running" }) }),
      task("wa", "Fix the footer", "auto", null, { by: review, repos: [SITE] }),
      ...(many ? [task("wc", "Sort the archive", "auto", null, { busy: false, stuckUntil: now + 5400 })] : []),
    ];
    const build = ws("@mac/w1", "Build the app");
    const there = [build, ws("@mac/w2", "Widget for the lock screen", { by: review, flow: "review", needs: many ? need("look", 9) : null, busy: !many, pullRequest: pr(211) })];
    const list = many
      ? [left(47, "Shorter invoice mails", "example/billing", need("blocked", 26, "One finding of the review is still open.")), left(45, "Dark mode for the reports", "example/billing", need("look", 50)), left(12, "Try the new charts", "example/charts", need("look", 70)), left(39, "Clean up the exports", "example/billing", need("merge", 74)), left(8, "First draft of the guide", "example/guide", need("look", 120))]
      : [];
    return { workspaces, peers: [{ ...state.peers[0], workspaces: there }], tabs: structuredClone(state.tabs), mine: { list, at: now - 20, error: null } };
  };
  const show = (part, then) => async (page) => {
    await page.evaluate((s) => window.__state(s), part);
    await page.waitForTimeout(300);
    await then?.(page);
  };
  const [none, few, many] = ["none", "few", "many"].map(scene);
  data.place.sidebarWidth = 300;
  data.shots = {
    none: show(none),
    few: show(few),
    many: show(many),
    all: show(many, (page) => page.getByRole("button", { name: /^\d+ more$/ }).click()),
    folded: show(many, (page) => page.locator('[data-section="Autopilot"] button[aria-expanded]').first().click()),
    pointed: show(many, async (page) => {
      await page.locator('[data-ws="w7"]').hover();
      await page.waitForTimeout(700);
    }),
    turn: show(few, async (page) => {
      await page.locator('[data-ws="wd"]').hover();
      await page.waitForTimeout(700);
    }),
    silent: show({ ...none, mine: { list: [], at: now - 1800, error: "gh did not answer in time" } }),
  };
}
