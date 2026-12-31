import { expect, test, type Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { App } from "./app";
import { closeByMenu } from "./parts";

const app = new App();
const page = (): Page => app.page;
const dialog = () => page().locator("[data-dialog]");
const row = (id: string) => page().locator(`[data-ws="${id}"]`);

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

test("tasks stay in their repository and branchless subagents stay with their starter", async () => {
  const personal = page().locator('[data-repository="workspaces"]');
  await expect(personal.locator("[data-ws-name]")).toHaveText(["Agent lead", "Agent one", "Agent deep", "Agent three", "Agent solo"]);
  const tasks = page().locator('[data-repository="no-repository"]');
  await expect(tasks.locator("[data-ws-name]")).toHaveText(["Agent two"]);
  await expect(row("two").locator("[data-waiting]")).toBeVisible();
  await expect(row("two").getByRole("button", { name: "Answer", exact: true })).toHaveCount(0);
  const fold = tasks.getByRole("button", { name: "No repository" });
  await fold.click();
  await expect(tasks.locator("[data-group-attention]")).toHaveText("1");
  await fold.click();
});

test("a workspace is one line and its hover details give the repository and pull request", async () => {
  const box = await row("solo").boundingBox();
  expect(box!.height).toBeLessThanOrEqual(30);
  await row("solo").hover();
  const tip = page().locator(".layer-tooltip");
  await expect(tip).toContainText("No repository");
  await expect(tip).toContainText("Pull request #10, draft");
});

test("the pull request is linked before the name without changing the workspace", async () => {
  await row("lead").click();
  const task = row("one");
  const pr = task.getByRole("button", { name: "Pull request #7, ready for review" });
  const [link, name] = await Promise.all([pr.boundingBox(), task.locator("[data-ws-name]").boundingBox()]);
  expect(link!.x + link!.width).toBeLessThanOrEqual(name!.x);
  const asked = page().waitForResponse((response) => response.url().includes("opener") && response.request().method() === "POST");
  await pr.click();
  expect((await asked).headers()["tauri-response"]).toBe("ok");
  await expect(row("lead")).toHaveAttribute("data-active", "true");
});

test("deep subagents keep the same shallow indent and their names line up", async () => {
  const left = async (id: string) => (await row(id).locator("[data-ws-name]").boundingBox())!.x;
  expect(await left("three")).toBe(await left("one"));
  expect(await left("deep")).toBe(await left("one"));
  expect(await left("deep")).toBeGreaterThan(await left("lead"));
});

test("a repository on a single computer has no repeated system icons", async () => {
  await expect(page().locator("[data-workspace-device]")).toHaveCount(0);
});

test("an agent of the desktop app is renamed, pinned and closed like any workspace", async () => {
  await row("two").dblclick();
  await page().getByRole("textbox", { name: "New name" }).fill("Colour of the button");
  await page().keyboard.press("Enter");
  await expect(row("two").locator("[data-ws-name]")).toHaveText("Colour of the button");
  await app.call("workspace.pin", { workspace: "two", pinned: true });
  await expect(row("two")).toHaveAttribute("data-pinned", "true");
  await expect(page().locator('[data-repository="no-repository"] [data-ws]').first()).toHaveAttribute("data-ws", "two");
  await app.call("workspace.pin", { workspace: "two", pinned: false });
  await app.call("workspace.close", { workspace: "two", force: true });
  await expect(row("two")).toHaveCount(0);
  await expect(row("lead")).toBeVisible();
});

test("a session closes with its agents, and the question says how many go along", async () => {
  await app.call("workspace.create", { cwd: app.work, name: "Other" });
  await row("one").click();
  await app.expectScreen("pone", ">");
  await app.type('$Host.UI.RawUI.WindowTitle = "$([char]0x25D0) review"; Start-Sleep 600');
  await expect.poll(async () => (await app.state()).tabs.pone.busy).toBe(true);
  const close = () => closeByMenu(row("lead"));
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
