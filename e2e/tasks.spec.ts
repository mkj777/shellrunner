import { expect, test, type Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { App } from "./app";

const app = new App();
const page = (): Page => app.page;
const dialog = () => page().locator("[data-dialog]");
const list = () => page().locator("[data-task-list]");

const task = (id: number, state: string, extra: object = {}) => ({
  id: `T${id}`,
  title: `Task number ${id}`,
  text: "Do the thing",
  kind: "feature",
  project: "owner/redpanda",
  state,
  model: "sonnet",
  effort: "medium",
  changed: 1000 - id,
  ...extra,
});

const book = {
  next: 20,
  list: [
    task(1, "needs you", { question: { text: "Which colour should the button be?", options: ["Red", "Blue"], kind: "question" } }),
    task(2, "checking", { pullRequest: { number: 7, url: "https://github.com/owner/redpanda/pull/7" } }),
    task(3, "done", {
      changed: 5000,
      pullRequest: { number: 5, url: "https://github.com/owner/redpanda/pull/5" },
      result: { summary: "Snoozing mails works.", decided: "Used a daily timer.", verified: "Ran the tests." },
    }),
    task(4, "stopped"),
    ...[5, 6, 7, 8, 9, 10, 11, 12].map((n) => task(n, "working")),
  ],
};

test.beforeAll(async () => {
  await app.setup((state) => {
    mkdirSync(state, { recursive: true });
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
  await expect(welcome.locator("[data-welcome-desktop]")).toContainText("Not connected");
  await expect(welcome.locator("[data-welcome-session]")).toContainText("Without the Claude desktop app");
  await expect(welcome).toContainText("must be running");
  await welcome.getByRole("button", { name: "Got it" }).click();
  await expect(dialog()).toHaveCount(0);
});

test("tasks stand above the workspaces, open ones first, the finished ones in one line", async () => {
  await expect(list()).toBeVisible();
  const above = await list().evaluate((el) => el.getBoundingClientRect().bottom <= document.querySelector("[data-ws-list]")!.getBoundingClientRect().top + 1);
  expect(above).toBe(true);
  const rows = list().locator("[data-task]");
  await expect(rows.first()).toHaveAttribute("data-state", "needs you");
  await expect(rows).toHaveCount(8);
  await expect(list().locator("[data-more]")).toHaveText("+ 2 more");
  const height = await rows.nth(1).locator("button").first().evaluate((el) => el.getBoundingClientRect().height);
  expect(height).toBe(24);
  await expect(list().locator("[data-done-line]")).toHaveText("2 done");
  await expect(list().locator("[data-task][data-state=done]")).toHaveCount(0);
  await list().locator("[data-done-line]").click();
  await expect(list().locator("[data-task][data-state=done]")).toHaveCount(1);
  await expect(list().locator("[data-task][data-state=stopped]")).toHaveCount(1);
});

test("a task that needs the user shows its question with the options", async () => {
  const first = list().locator("[data-task]").first();
  await expect(first.locator("[data-task-question]")).toContainText("Which colour should the button be?");
  await expect(first.getByRole("button", { name: "Red", exact: true })).toBeVisible();
  await expect(first.getByRole("button", { name: "Blue", exact: true })).toBeVisible();
  await expect(first).toContainText("Sonnet, medium effort");
});

test("a finished task shows its result with the link and no workspace row", async () => {
  const line = list().locator("[data-done-line]");
  if ((await line.getAttribute("aria-expanded")) !== "true") await line.click();
  const done = list().locator("[data-task][data-state=done]");
  await done.locator("button").first().click();
  await expect(done.locator("[data-task-result]")).toContainText("Snoozing mails works.");
  await expect(done.locator("[data-task-result]")).toContainText("Used a daily timer.");
  await expect(done.getByRole("button", { name: "Pull request" })).toBeVisible();
  const shown = await page().locator("[data-ws-list] [data-ws]").count();
  expect(shown).toBeLessThanOrEqual(1);
});

test("a narrow sidebar hides the project, and the tasks look right in dark and light", async () => {
  await expect(list().locator("[data-task]").first().locator("button").first()).toContainText("redpanda");
  await page().evaluate(() => {
    const key = "shellrunner.ui.v1";
    const saved = JSON.parse(localStorage.getItem(key) ?? "{}");
    localStorage.setItem(key, JSON.stringify({ ...saved, sidebarWidth: 210 }));
  });
  await page().reload();
  await expect(list()).toBeVisible();
  await expect(list().locator("[data-task]").first().locator("button").first()).not.toContainText("redpanda");
  for (const scheme of ["dark", "light"] as const) {
    await page().emulateMedia({ colorScheme: scheme });
    await expect(list()).toBeVisible();
    await list().screenshot({ path: join(app.root, `tasks-${scheme}.png`) });
  }
  console.log(`screenshots in ${app.root}`);
});
