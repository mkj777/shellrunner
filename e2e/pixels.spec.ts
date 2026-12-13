import { expect, test } from "@playwright/test";
import { App } from "./app";

const app = new App();
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const tabs: string[] = [];
const lost: string[] = [];

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  app.page.on("console", (m) => {
    if (/WebGL|webglcontext/i.test(m.text())) lost.push(m.text());
  });
  await app.page.getByRole("dialog").getByRole("button", { name: "Not now" }).click();
  await app.call("settings.set", { startDir: app.work });
});

test.afterAll(async () => {
  await app.shutdown();
});

const rows = (label: string) =>
  `1..60 | % { "$([char]27)[3$($_ % 7 + 1)m${label} row $_ $([string][char]0x2500 * 30) $([char]0x276F) $([char]0x25CF)$([char]27)[0m" }`;

async function painted(tab: string, scratch: boolean): Promise<Buffer> {
  await app.page.evaluate(([t, s]) => (window as any).__shellrunnerTest.repaint(t, s), [tab, scratch] as const);
  await sleep(250);
  return app.page.locator(`.term[data-tab="${tab}"] .xterm-screen`).screenshot();
}

/** What is on the screen is what drawing the terminal from scratch would give. */
async function drawnRight(tab: string, when: string) {
  await expect(app.page.locator(`.term[data-tab="${tab}"]`)).toBeVisible();
  await sleep(400);
  const seen = await painted(tab, false);
  const fresh = await painted(tab, true);
  if (!seen.equals(fresh)) {
    await test.info().attach(`${when} seen`, { body: seen, contentType: "image/png" });
    await test.info().attach(`${when} fresh`, { body: fresh, contentType: "image/png" });
  }
  expect.soft(seen.equals(fresh), when).toBe(true);
}

async function open(tab: string) {
  const index = (await app.state()).workspaces.findIndex((w: any) => JSON.stringify(w).includes(`"${tab}"`));
  await app.page.locator("[data-ws-list] [data-ws]").nth(index).click();
}

const onlyVisibleTerminalsHoldAContext = async () => {
  const terminals = await app.page.locator(".term:visible").count();
  await expect.poll(() => app.page.locator(".term:not(:visible) .xterm-screen canvas").count()).toBe(0);
  expect(await app.page.locator(".term .xterm-screen canvas").count()).toBeLessThanOrEqual(terminals * 2);
};

test("twenty terminals show what they hold, however often one switches", async () => {
  test.setTimeout(240_000);
  for (let n = 0; n < 20; n++) {
    const before = Object.keys((await app.state()).tabs);
    await app.page.getByRole("button", { name: "New workspace" }).first().click();
    await app.page.locator("[data-launcher] [data-choice]").first().click();
    await expect.poll(async () => Object.keys((await app.state()).tabs).length).toBe(before.length + 1);
    const tab = Object.keys((await app.state()).tabs).find((t) => !before.includes(t))!;
    tabs.push(tab);
    await app.expectScreen(tab, "work>");
    await app.type(rows(`terminal ${n}`));
    await app.expectScreen(tab, `terminal ${n} row 60`);
  }
  await onlyVisibleTerminalsHoldAContext();
  for (const n of [0, 19, 1, 18, 2, 0, 10, 3, 19, 0]) {
    await open(tabs[n]);
    await drawnRight(tabs[n], `terminal ${n}`);
  }
  expect(lost).toEqual([]);
});

test("output that arrived while a terminal was hidden is drawn right", async () => {
  const [first, second] = tabs;
  await open(second);
  await app.call("term.input", { tab: first, data: `cls; ${rows("meanwhile")}\r`, user: true });
  await app.expectScreen(first, "meanwhile row 60");
  await open(first);
  await drawnRight(first, "after hidden output");
});

test("two terminals side by side are both drawn right while one switches", async () => {
  const [first, second] = tabs;
  await open(first);
  await app.page.locator(`.term[data-tab="${first}"]`).click();
  await app.page.keyboard.press("Control+Shift+D");
  await expect(app.page.locator(".term:visible")).toHaveCount(2);
  const beside = (await app.page.locator(".term:visible").evaluateAll((els) => els.map((e) => (e as HTMLElement).dataset.tab!))).find(
    (t) => t !== first,
  )!;
  await app.expectScreen(beside, "work>");
  await app.type(rows("beside"));
  await app.expectScreen(beside, "beside row 60");
  for (let i = 0; i < 4; i++) {
    await open(second);
    await open(first);
  }
  await drawnRight(first, "left of the split");
  await drawnRight(beside, "right of the split");
  await onlyVisibleTerminalsHoldAContext();
});

test("a narrower and wider pane leaves no leftovers in any terminal", async () => {
  const [first, second] = tabs;
  for (let i = 0; i < 4; i++) {
    await app.page.keyboard.press("Control+Shift+B");
    await sleep(300);
    await drawnRight(first, `sidebar toggled ${i + 1} times`);
  }
  await open(second);
  await drawnRight(second, "the other workspace");
  await open(first);
  await drawnRight(first, "this workspace");
  expect(lost).toEqual([]);
});
