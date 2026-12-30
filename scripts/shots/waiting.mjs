const pr = (number, draft = true, checks = null) => ({ number, url: `https://github.com/example/example-app/pull/${number}`, draft, checks });
const APP = "example/example-app";
const SITE = "example/website";

/** Sample data for the variants of the list of what waits: `<variant>-<how much>[-open]`. */
export default function change(data) {
  const { ws, state } = data;
  const lead = ws("w1", "Plan the release", { busy: true });
  const task = (id, name, flow, extra = {}) => ws(id, name, { flow, ...extra });
  const base = (needs) => [
    ws("w0", "Notes", { pinned: true, repos: [], agent: null }),
    lead,
    task("w2", "Login page forgets the language", "auto", { by: lead, busy: true }),
    task("w3", "New start page", "review", { by: lead, pullRequest: pr(214), needs, busy: !needs }),
    task("w4", "Move the settings", "review", { by: lead, busy: true, pullRequest: pr(216) }),
    task("w5", "Tests for the export", "auto", { by: lead, busy: true, pullRequest: pr(209, false, { state: "running" }) }),
  ];
  const few = () => [
    ...base(true),
    ws("w9", "website", { repos: [SITE] }),
    task("wa", "Fix the footer", "auto", { by: { name: "Review" }, repos: [SITE], busy: true }),
  ];
  const many = () => [
    ...base(true),
    task("w6", "Smaller icons", "review", { by: lead, needs: true, waiting: 1 }),
    task("w7", "Speed up the search", "auto", { by: lead, needs: true, pullRequest: pr(203, false, { state: "failed", failed: ["check"] }) }),
    ws("w9", "website", { repos: [SITE] }),
    task("wa", "Fix the footer", "auto", { by: { name: "Review" }, repos: [SITE], busy: true }),
    task("wb", "Price table for phones", "review", { by: { name: "Review" }, repos: [SITE], needs: true, pullRequest: pr(88) }),
  ];
  const calm = () => [...base(false), ws("w9", "website", { repos: [SITE] }), task("wa", "Fix the footer", "auto", { by: { name: "Review" }, repos: [SITE], busy: true })];
  const mac = (needs) => [ws("@mac/w1", "Build the app"), task("@mac/w2", "Widget for the lock screen", "review", { by: { name: "Review" }, needs, busy: !needs, pullRequest: pr(211) })];

  const start = { kind: "draft", title: "New start page", at: APP, number: 214, say: "Look at the draft", since: "2 h", ws: "w3" };
  const icons = { kind: "question", title: "Smaller icons", at: APP, number: 198, say: "Answer: Should the old icons stay for printed pages?", since: "25 min", ws: "w6" };
  const running = [
    { kind: "review", title: "Move the settings", at: APP, number: 216, say: "Working on the draft", since: "40 min", ws: "w4" },
    { kind: "auto", title: "Login page forgets the language", at: APP, number: 212, say: "Working", since: "12 min", ws: "w2" },
    { kind: "auto", title: "Tests for the export", at: APP, number: 209, say: "Checks and review running", since: "6 min", ws: "w5" },
    { kind: "auto", title: "Fix the footer", at: SITE, number: 91, say: "Working", since: "3 min", ws: "wa" },
  ];
  /** `ws` writes the tabs into one shared object, so each amount keeps its own copy. */
  const scene = (own, needs) => {
    const workspaces = own();
    const peers = [{ ...state.peers[0], workspaces: mac(needs) }];
    return { workspaces, peers, tabs: structuredClone(state.tabs) };
  };
  const lists = {
    none: { ...scene(calm, false), wait: [], stuck: [], running: [{ ...start, kind: "review", say: "Working on the draft", since: "50 min" }, ...running] },
    few: { ...scene(few, false), wait: [start], stuck: [], running },
    many: {
      ...scene(many, true),
      wait: [
        { kind: "call", title: "Fix the footer", at: SITE, number: 91, say: "Allow or deny a blocked call: Bash", since: "4 min", ws: "wa" },
        icons,
        { kind: "tries", title: "Speed up the search", at: APP, number: 203, say: "Decide: check still fails after two fixes", since: "1 h", ws: "w7" },
        start,
        { kind: "draft", title: "Price table for phones", at: SITE, number: 88, say: "Look at the draft", since: "5 h", ws: "wb" },
        { kind: "draft", title: "Widget for the lock screen", at: APP, number: 211, say: "Look at the draft", since: "9 h", ws: "@mac/w2", computer: "MacBook" },
        { kind: "finding", title: "Shorter invoice mails", at: "example/billing", number: 47, say: "Not merged: one finding of the review is open", since: "1 day" },
        { kind: "draft", title: "Dark mode for the reports", at: "example/billing", number: 45, say: "Look at the draft", since: "2 days" },
      ],
      stuck: [{ kind: "limit", title: "Sort the archive", at: APP, number: 207, say: "Limit of all work accounts is full until 17:40", since: "35 min" }],
      running,
    },
  };
  data.place.sidebarWidth = 300;
  data.shots = {};
  for (const variant of ["a", "b", "c"])
    for (const [much, { workspaces, peers, tabs, ...rest }] of Object.entries(lists))
      for (const open of [false, true])
        data.shots[`${variant}-${much}${open ? "-open" : ""}`] = async (page) => {
          await page.evaluate((s) => window.__state(s), { workspaces, peers, tabs, proto: { variant, open, ...rest } });
          await page.waitForTimeout(300);
        };
}
