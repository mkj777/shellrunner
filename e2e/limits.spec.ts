import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { App } from "./app";
import { parts } from "./parts";

const app = new App();
const { page, items, dialog, accounts, settingsTab } = parts(app);

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
});

test.afterAll(async () => {
  await app.shutdown();
});

test("a first start says what changes and touches nothing before consent", async () => {
  await expect(dialog()).toContainText("What shellrunner changes", { timeout: 30_000 });
  await dialog().getByRole("button", { name: "Not now" }).click();
  expect(app.read(".claude", "settings.json")).toBe("");
  await page().getByRole("button", { name: "Settings" }).click();
  await expect(dialog()).not.toContainText("Agent tools");
  await expect(dialog().getByRole("tab", { name: "Accounts & agents" }).locator("[data-warns]")).toBeVisible();
  await settingsTab("Accounts & agents");
  await expect(dialog()).toContainText("Agents cannot report yet");
  await dialog().getByRole("button", { name: "Set up" }).click();
  await dialog().getByRole("button", { name: "Apply changes" }).click();
  await expect.poll(() => app.read(".claude", "settings.json"), { timeout: 30_000 }).toContain("agent hook");
  await dialog().getByRole("button", { name: "Got it" }).click();
  await expect(dialog()).toHaveCount(0);
});

test("the Claude desktop app is connected by itself and stays disconnected until Connect", async () => {
  mkdirSync(join(app.home, "Claude desktop"), { recursive: true });
  await expect.poll(() => app.read("Claude desktop", "claude_desktop_config.json"), { timeout: 40_000 }).toContain("SHELLRUNNER_DESKTOP");
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Accounts & agents");
  const row = dialog().locator("[data-desktop]");
  await expect(row).toContainText("Waiting for Claude");
  await row.getByRole("button", { name: "Disconnect" }).click();
  await expect.poll(() => app.read("Claude desktop", "claude_desktop_config.json")).not.toContain("SHELLRUNNER_DESKTOP");
  await expect(row).toContainText("Disconnected");
  await row.getByRole("button", { name: "Connect" }).click();
  await expect.poll(() => app.read("Claude desktop", "claude_desktop_config.json"), { timeout: 30_000 }).toContain("SHELLRUNNER_DESKTOP");
  await page().keyboard.press("Escape");
});

test("limits of every account show with a weekly forecast", async () => {
  await expect(accounts()).toHaveCount(3);
  await page().mouse.move(600, 300);
  for (const account of await accounts().all()) await expect(account).toBeVisible();
  await expect(accounts().first().locator("[data-detail]")).toBeHidden();
  await page().locator("[data-limits]").hover();
  await expect(accounts().first()).toContainText("41%");
  await expect(page().locator('[data-account=".codex"]')).toContainText("17%");
  await expect(accounts().first().locator("[data-detail]")).toBeVisible();
});

for (const { what, error, problem, closed } of [
  { what: "old values", error: null, problem: null, closed: /\d%/ },
  { what: "an expired login", error: "Token expired – start claude once", problem: "Token expired – start claude once", closed: /^5h ?\d+%$/ },
  { what: "a failed fetch", error: "No connection", problem: "No connection", closed: /\d%/ },
])
  test(`${what} show only in the open limits`, async () => {
    const account = accounts().first();
    // A state the host sends meanwhile puts the real values back.
    await expect(async () => {
      await page().evaluate((error) => {
        const { usage } = (window as any).__shellrunnerTest.state();
        usage[".claude"] = { ...usage[".claude"], error, fetchedAt: Date.now() - 20 * 60_000 };
      }, error);
      // The open limits lie over the list.
      await page().mouse.move(600, 300);
      await items().first().click({ button: "right" });
      await expect(page().getByRole("menu")).toBeVisible();
      await page().keyboard.press("Escape");
      await expect(page().getByRole("menu")).toHaveCount(0);
      const quick = { timeout: 2_000 };
      await expect(account.locator('[data-closed-limit="5h"]')).toHaveText(closed, quick);
      await expect(account.locator("[data-age]")).toBeHidden(quick);
      if (problem) await expect(account.locator("[data-problem]")).toBeHidden(quick);
      await page().locator("[data-limits]").hover();
      await expect(account.locator("[data-age]")).toHaveText("20 min", quick);
      await expect(account.getByRole("img", { name: "Last update" })).toBeVisible(quick);
      if (problem) await expect(account.locator("[data-problem]")).toHaveText(problem, quick);
      else await expect(account.locator("[data-problem]")).toHaveCount(0, quick);
    }).toPass();
  });

test("an agent CLI that is installed or removed meanwhile shows in the open limits", async () => {
  test.setTimeout(120_000);
  const folder = join(app.home, ".local", "bin");
  const modules = join(folder, "node_modules", "@earendil-works", "pi-coding-agent");
  const clis = page().locator("[data-clis]");
  await page().mouse.move(600, 300);
  await expect(clis.locator('[data-cli="pi"]')).toHaveCount(0);
  mkdirSync(modules, { recursive: true });
  writeFileSync(join(modules, "package.json"), JSON.stringify({ name: "@earendil-works/pi-coding-agent", version: "1.2.3" }));
  writeFileSync(join(modules, "cli.js"), "");
  writeFileSync(join(folder, "pi.cmd"), '@node "%~dp0\\node_modules\\@earendil-works\\pi-coding-agent\\cli.js" %*\r\n');
  await expect(clis.locator('[data-cli="pi"]')).toHaveCount(1, { timeout: 45_000 });
  await expect(clis).toBeHidden();
  await page().locator("[data-limits]").hover();
  await expect(clis.getByLabel("Pi 1.2.3")).toBeVisible();
  rmSync(join(folder, "pi.cmd"));
  await expect(clis.locator('[data-cli="pi"]')).toHaveCount(0, { timeout: 45_000 });
});

test("every corner resizes the window, and the maximized one closes in its corner", async () => {
  const at = (side: "left" | "right", edge: "top" | "bottom", inset: number) =>
    page().evaluate(
      ([side, edge, inset]) => {
        const hit = document.elementFromPoint(side === "left" ? inset : innerWidth - 1 - inset, edge === "top" ? inset : innerHeight - 1 - inset);
        return hit?.closest("[data-resize]")?.getAttribute("data-resize") ?? hit?.closest("button")?.getAttribute("aria-label");
      },
      [side, edge, inset] as const,
    );
  await page().mouse.move(600, 300);
  await expect(page().locator("[data-limits]")).toBeVisible();
  expect(await at("left", "top", 6)).toBe("NorthWest");
  expect(await at("right", "top", 6)).toBe("NorthEast");
  expect(await at("left", "bottom", 6)).toBe("SouthWest");
  expect(await at("right", "bottom", 6)).toBe("SouthEast");
  expect(await at("right", "top", 14)).toBe("Close window");
  expect(app.dragCorners()).toEqual({ NorthWest: "60,60", NorthEast: "60,60", SouthEast: "60,60", SouthWest: "60,60" });

  await page().getByRole("button", { name: "Maximize" }).click();
  await expect(page().locator("#app")).toHaveClass(/maximized/);
  await expect(page().locator("[data-resize]")).toHaveCount(0);
  expect(await at("right", "top", 0)).toBe("Close window");
  await page().getByRole("button", { name: "Maximize" }).click();
  await expect(page().locator("#app")).not.toHaveClass(/maximized/);
});

test("both limits show while the limits are closed", async () => {
  const limit = (name: string) => accounts().first().locator(`[data-closed-limit="${name}"]`);
  const used = (pct: number) =>
    writeFileSync(join(app.home, ".claude", "shellrunner-limits.json"), JSON.stringify({ at: Date.now() / 1000, rate_limits: { five_hour: { used_percentage: pct, resets_at: 4070908800 }, seven_day: { used_percentage: 0, resets_at: 4071254400 } } }));
  await page().mouse.move(600, 300);
  await expect(limit("5h").filter({ hasText: "92%" })).toHaveCount(0);
  used(92);
  await expect(limit("5h")).toHaveText("5h 92%", { timeout: 30_000 });
  await expect(limit("7d")).toHaveText("7d 0%");
  await expect(accounts().first().locator("[data-detail]")).toBeHidden();
});
