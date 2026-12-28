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
  return still(tab);
}

/** A picture of the terminal once two in a row are the same, as a busy computer draws late. */
async function still(tab: string): Promise<Buffer> {
  const picture = () => app.page.locator(`.term[data-tab="${tab}"] .xterm-screen`).screenshot();
  let last = await picture();
  await expect
    .poll(async () => {
      const before = last;
      last = await picture();
      return last.equals(before);
    }, { intervals: [250] })
    .toBe(true);
  return last;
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

test("terminals show what they hold, however often one switches @extended", async () => {
  test.setTimeout(120_000);
  for (let n = 0; n < 4; n++) {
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
  for (const n of [0, 3, 1, 2, 0, 3, 0]) {
    await open(tabs[n]);
    await drawnRight(tabs[n], `terminal ${n}`);
  }
  expect(lost).toEqual([]);
});
