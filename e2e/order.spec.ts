import { expect, test, type Page } from "@playwright/test";
import { App } from "./app";

const app = new App();
const page = (): Page => app.page;

test.beforeAll(async () => {
  await app.setup();
  await page().getByRole("dialog").getByRole("button", { name: "Not now" }).click();
  await app.call("settings.set", { startDir: app.work });
});

test.afterAll(async () => {
  await app.shutdown();
});

test("requests of the window reach the host in the order they were sent", async () => {
  const before = Object.keys((await app.state()).tabs);
  await page().getByRole("button", { name: "New workspace" }).first().click();
  await page().locator("[data-launcher] [data-choice]").first().click();
  await expect.poll(async () => Object.keys((await app.state()).tabs).length).toBe(before.length + 1);
  const tab = Object.keys((await app.state()).tabs).find((t) => !before.includes(t))!;
  await app.expectScreen(tab, "work>");
  const letters = Array.from({ length: 400 }, (_, i) => String.fromCharCode(97 + (i % 26)));
  const sent = `"${letters.join("")}"`;
  await page().evaluate(
    ([t, parts]) => Promise.all(parts.map((d) => (window as any).__shellrunnerTest.call("term.input", { tab: t, data: d, user: true }))),
    [tab, [...sent, "\r"]] as const,
  );
  const squash = async () => (await app.call<{ text: string }>("term.text", { tab, lines: 100 })).text.replace(/\s+/g, "");
  await expect.poll(squash, { timeout: 15_000 }).toContain(letters.join("") + `"`);
});
