import { expect, test, type Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { App } from "./app";

const app = new App();
const page = (): Page => app.page;
const dialog = () => page().locator("[data-dialog]");
const row = (id: string) => page().locator(`[data-ws="${id}"]`);
const desktop = () => page().locator("[data-desktop-session]");

const agent = (id: string, starter: string | null) => ({
  id,
  customName: `Agent ${id}`,
  fixedName: null,
  pinned: false,
  account: "",
  root: { type: "pane", id: `n${id}`, tabs: [`p${id}`], active: `p${id}` },
  starter,
});

/** `lead` started `one` and `three`, which has no pull request, and `one` started `deep` after that; `lead` and `three` have none, `solo` works on its own; the Claude desktop app started `two`, whose task has a question. */
const layout = () => {
  const requests: Record<string, object> = { one: { number: 7, url: `${app.url}/page/7`, draft: false }, two: { number: 8, url: `${app.url}/page/8`, draft: true }, deep: { number: 9, url: `${app.url}/page/9`, draft: true }, solo: { number: 10, url: `${app.url}/page/10`, draft: true } };
  const workspaces = [agent("two", "claude-desktop"), agent("lead", null), agent("one", "plead"), agent("three", "plead"), agent("deep", "pone"), agent("solo", null)];
  const tabs = Object.fromEntries(workspaces.map((w) => [`p${w.id}`, { kind: "term", cwd: app.work, pull_request: requests[w.id] ?? null }]));
  return { workspaces, detached: [], tabs, starters_recalled: true, next: 9, run: "e2e" };
};

const question = { text: "Which colour should the button be?", options: ["Red", "Blue"], kind: "question" };
const book = { next: 1, list: [{ id: "T1", title: "Agent two", text: "Do it", project: "owner/redpanda", state: "needs you", agent: "ptwo", from: "claude-desktop", question }] };

test.beforeAll(async () => {
  await app.setup((state) => {
    mkdirSync(state, { recursive: true });
    writeFileSync(join(state, "layout.json"), JSON.stringify(layout()));
    writeFileSync(join(state, "tasks.json"), JSON.stringify(book));
  });
});

test.afterAll(async () => {
  await app.shutdown();
});

test("the first start ends with one welcome screen that says what to say to Claude", async () => {
  await dialog().getByRole("button", { name: "Apply changes" }).click();
  const welcome = dialog().filter({ hasText: "Hand out your first task" });
  await expect(welcome).toBeVisible();
  await expect(welcome.locator("[data-welcome-example]")).toContainText("I want");
  await expect(welcome.locator("[data-welcome-desktop]")).toContainText("Not found");
  await expect(welcome.locator("[data-welcome-session]")).toContainText("Without the Claude desktop app");
  await expect(welcome).toContainText("must be running");
  await welcome.getByRole("button", { name: "Got it" }).click();
  await expect(dialog()).toHaveCount(0);
});

test("agents stand under the session or the desktop app that started them, and there is no task list", async () => {
  await expect(page().locator("[data-task-list]")).toHaveCount(0);
  await expect(page().getByRole("group", { name: "Started by Agent lead" }).locator("[data-ws]")).toHaveText([/Agent one/, /Agent deep/, /Agent three/]);
  await expect(page().getByRole("group", { name: "Started by Agent one" }).locator("[data-ws]")).toHaveText([/Agent deep/]);
  await expect(desktop()).toContainText("Desktop Session");
  await expect(desktop().locator("[data-ws]")).toHaveCount(1);
  await expect(desktop().locator("[data-ws]")).toHaveAttribute("data-ws", "two");
  await expect(row("two").getByRole("img", { name: "Waits for you" })).toBeVisible();
  await expect(row("two").locator("[data-badge]")).toHaveCount(0);
  const below = await desktop().evaluate((el) => el.getBoundingClientRect().top >= document.querySelector('[data-ws="one"]')!.getBoundingClientRect().bottom);
  expect(below).toBe(true);
});

test("an agent's row shows its pull request and opens it without going to the workspace", async () => {
  const ready = row("one").getByRole("button", { name: "Pull request #7, ready for review" });
  await expect(ready).toHaveText("#7");
  await expect(row("two").getByRole("button", { name: "Pull request #8, draft" })).toHaveText("#8");
  await expect(row("lead").locator("[data-pull-request]")).toHaveCount(0);
  for (const id of ["one", "two"]) {
    const [sign, name] = await Promise.all(["[data-pull-request]", "[data-ws-name]"].map((part) => row(id).locator(part).boundingBox()));
    expect(sign!.x + sign!.width).toBeLessThanOrEqual(name!.x);
  }
  await row("lead").click();
  for (const open of [() => ready.click(), () => ready.press("Enter")]) {
    const asked = page().waitForResponse((r) => r.url().includes("opener") && r.request().method() === "POST");
    await open();
    expect((await asked).headers()["tauri-response"]).toBe("ok");
    await expect(row("lead")).toHaveAttribute("data-active", "true");
  }
});

test("an agent without a pull request has a sign in its place, and its name stands where the others do", async () => {
  await expect(row("three").getByRole("img", { name: "No pull request" })).toBeVisible();
  await expect(row("three").locator("[data-pull-request]")).toHaveCount(0);
  await expect(page().locator("[data-no-pull-request]")).toHaveCount(1);
  const left = async (id: string) => (await row(id).locator("[data-ws-name]").boundingBox())!.x;
  expect(await left("three")).toBe(await left("one"));
  expect(await left("two")).toBe(await left("one"));
});

test("what a subagent started stands further in, with its pull request", async () => {
  const left = async (id: string, part: string) => (await row(id).locator(part).boundingBox())!.x;
  for (const part of ["[data-pull-request]", "[data-ws-name]"]) expect(await left("deep", part)).toBeGreaterThan(await left("one", part));
});

test("a workspace that works on a pull request itself shows it left of its repository line", async () => {
  const sign = row("solo").getByRole("button", { name: "Pull request #10, draft" });
  await expect(sign).toHaveText("#10");
  const [at, name, line] = (await Promise.all([sign, row("solo").locator("[data-ws-name]"), row("solo").locator("[data-repo], [data-no-repo]")].map((l) => l.boundingBox()))).map((b) => b!);
  expect(at.y).toBeGreaterThan(name.y + name.height / 2);
  expect(at.x + at.width).toBeLessThanOrEqual(line.x);
  await row("lead").click();
  await sign.click();
  await expect(row("lead")).toHaveAttribute("data-active", "true");
});

test("the line of a computer says which system it runs", async () => {
  const mark = page().locator("[data-own-computer]").getByRole("img", { name: process.platform === "darwin" ? "macOS" : "Windows" });
  await expect(mark).toBeVisible();
});

test("a click on the desktop session folds its agents and keeps the number of open questions", async () => {
  const head = desktop().getByRole("button", { name: /Desktop Session/ });
  await head.click();
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await expect(row("two")).toHaveCount(0);
  await expect(head).toContainText("1");
  await head.click();
  await expect(row("two")).toBeVisible();
});

test("the desktop session goes with its last agent", async () => {
  await row("two").click();
  await expect(row("two")).toHaveAttribute("data-active", "true");
  await app.call("workspace.close", { workspace: "two", force: true });
  await expect(desktop()).toHaveCount(0);
  await expect(row("lead")).toBeVisible();
});

test("a session closes with its agents, and the question says how many go along", async () => {
  await app.call("workspace.create", { cwd: app.work, name: "Other" });
  await row("one").click();
  await app.expectScreen("pone", ">");
  await app.type('$Host.UI.RawUI.WindowTitle = "$([char]0x25D0) review"; Start-Sleep 600');
  await expect.poll(async () => (await app.state()).tabs.pone.busy).toBe(true);
  const close = async () => {
    await row("lead").hover();
    await row("lead").getByRole("button", { name: "Close" }).click();
  };
  await close();
  await expect(dialog()).toContainText("3 subagents");
  await expect(dialog()).toContainText("1 still working");
  await dialog().getByRole("button", { name: "Cancel" }).click();
  await expect(dialog()).toHaveCount(0);
  await expect(row("one")).toBeVisible();
  await close();
  await dialog().getByRole("button", { name: "Close all" }).click();
  await expect(row("lead")).toHaveCount(0);
  await expect(row("one")).toHaveCount(0);
  await expect(row("three")).toHaveCount(0);
  await expect(row("deep")).toHaveCount(0);
  await expect(page().locator("[data-ws]")).toHaveCount(2);
});
