import { expect, test } from "@playwright/test";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { App, EXE } from "./app";

const app = new App();
const page = () => app.page;
const dialog = () => page().locator("[data-dialog]");
const hint = () => page().locator("[data-update]");
const button = (name: string) => dialog().getByRole("button", { name, exact: true });
const visible = () => page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:window|is_visible", { label: "main" }));
const stored = (key: string) => page().evaluate((k) => localStorage.getItem(k), key);

/** Puts a release 9.9.9 in place of the updater; its install fails with `failure` if one is given. `keeperIsNew` says whether it has another keeper. Returns what the updater was asked since. */
async function release(failure?: string, keeperIsNew = false) {
  const { keeper } = await app.call("background.status");
  await page().evaluate(
    ({ announced, failure }) => {
      const w = window as any;
      w.__updateCalls = [];
      w.__updateFails = failure;
      w.__shellrunnerUpdate = async () => {
        w.__updateCalls.push("check");
        return {
          version: "9.9.9",
          currentVersion: "0.0.1",
          rawJson: announced,
          download: async () => void w.__updateCalls.push("download"),
          install: async () => {
            w.__updateCalls.push("install");
            if (w.__updateFails) throw w.__updateFails;
          },
        };
      };
    },
    {
      announced: {
        keeper_protocol: keeper.protocol,
        releases: [
          { version: "9.9.9", app: ["A calmer sidebar"], terminals: keeperIsNew ? ["Faster shells"] : [], keeper: keeperIsNew },
          { version: keeper.version, app: ["Older news"], terminals: [], keeper: false },
        ],
      },
      failure,
    },
  );
  return () => page().evaluate(() => (window as any).__updateCalls as string[]);
}

/** What the window does at its start in a release build. */
const start = () => page().evaluate(async () => void (await import("/src/app/updates.ts" as string)).returnToUpdate(Promise.resolve()));

const terminal = async () => Object.keys((await app.state()).tabs)[0];
const keeperTerminal = async () => (await app.call("background.status")).keeper.terminals[0];

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  await app.call("workspace.create");
});

test.afterAll(async () => {
  await app.shutdown();
});

test("the question put off waits for the setup dialog, and no question answers another", async () => {
  await expect(dialog()).toContainText("What shellrunner changes");
  const calls = await release(undefined, true);
  await page().evaluate(() => localStorage.setItem("shellrunner.update.later", "9.9.9"));
  await start();
  await expect(hint()).toContainText("shellrunner 9.9.9");
  await expect(hint().locator('[data-part="Terminals"]')).toContainText("keeps running");
  await expect(dialog()).toContainText("What shellrunner changes");
  await expect.poll(terminal).toBeTruthy();
  for (let i = 0; i < 2; i++) await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "quit" }));
  await expect(dialog()).toContainText("Quit shellrunner?");
  await button("Cancel").click();
  await expect(dialog()).toContainText("What shellrunner changes");
  expect(await stored("shellrunner.setup.skipped")).toBeNull();
  await button("Not now").click();
  await expect(dialog()).toContainText("Install 9.9.9?");
  await expect(dialog().locator('[data-part="App"]')).toContainText("A calmer sidebar");
  await expect(dialog()).not.toContainText("Older news");
  await expect(dialog().locator('[data-part="Terminals"]')).toContainText("keeps running");
  await expect(dialog().locator('[data-part="Terminals"]')).toContainText("Faster shells");
  await expect(button("Restart everything")).toBeVisible();
  await expect(button("Install")).toBeFocused();
  await page().keyboard.press("Escape");
  await expect(dialog()).toHaveCount(0);
  expect(await stored("shellrunner.update.later")).toBe("9.9.9");
  expect(await calls()).not.toContain("install");
});

test("a failed install leaves a working window and can be tried again", async () => {
  const calls = await release("no space left", true);
  const before = await app.call("background.status");
  await hint().getByRole("button", { name: "Install" }).click();
  await button("Restart everything").click();
  await expect(page().getByText("Update failed: no space left")).toBeVisible({ timeout: 20_000 });
  expect(await calls()).toEqual(["install"]);
  await expect.poll(() => app.call("background.status").then((s) => s.host.pid, () => before.host.pid), { timeout: 20_000 }).not.toBe(before.host.pid);
  await hint().getByRole("button", { name: "Install" }).click();
  await expect(dialog()).toContainText("Install 9.9.9?");
  await page().keyboard.press("Escape");
  expect(await stored("shellrunner.show")).toBeNull();
  await hint().getByRole("button", { name: "Dismiss" }).click();
  await expect(hint()).toHaveCount(0);
});

test("a window that started hidden shows itself after an update, and terminals stay", async () => {
  await app.closeWindow();
  await app.open(["--hidden"]);
  expect(await visible()).toBe(false);
  await release();
  await expect.poll(keeperTerminal).toBeTruthy();
  const kept = await keeperTerminal();
  await page().evaluate(() => localStorage.setItem("shellrunner.update.later", "9.9.9"));
  await start();
  await expect(dialog().locator('[data-part="Terminals"]')).toContainText("No Changes");
  await expect(button("Later")).toBeVisible();
  await expect(button("Restart everything")).toHaveCount(0);
  await button("Install").click();
  await app.restarted();
  await expect.poll(visible).toBe(true);
  expect((await keeperTerminal()).pid).toBe(kept.pid);
});

test("Restart everything in the settings starts a new keeper and shows the window", async () => {
  const before = await app.call("background.status");
  await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:window|hide", { label: "main" }));
  await page().getByRole("button", { name: "Settings" }).click();
  await button("Restart everything").click();
  await expect(dialog()).toContainText("1 terminal ends.");
  await button("Restart everything").click();
  await app.restarted();
  await expect.poll(visible).toBe(true);
  expect((await app.call("background.status")).keeper.pid).not.toBe(before.keeper.pid);
});

test("Restart window in the settings starts a new window and host and keeps the terminals", async () => {
  await expect.poll(keeperTerminal).toBeTruthy();
  const [before, kept] = [await app.call("background.status"), await keeperTerminal()];
  await page().getByRole("button", { name: "Settings" }).click();
  await expect(dialog().locator("[data-background] button", { hasText: "Restart" })).toHaveText(["Restart window", "Restart everything"]);
  await button("Restart window").click();
  await app.restarted();
  await expect.poll(visible).toBe(true);
  const after = await app.call("background.status");
  expect(after.host.pid).not.toBe(before.host.pid);
  expect(after.keeper.pid).toBe(before.keeper.pid);
  expect((await keeperTerminal()).pid).toBe(kept.pid);
});

test("an update leaves nothing of the old version but the keeper", async () => {
  const version = () => page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("host_version"));
  const own = await version();
  const old = own.replace(/.$/, "9");
  await app.call("background.quit").catch(() => {});
  await app.closeWindow();
  const folder = join(app.root, "app");
  mkdirSync(folder);
  app.exe = join(folder, "shellrunner.exe");
  const pattern = new RegExp(`(?<!\\.)${own.replaceAll(".", "\\.")}(?!\\.)`, "g");
  writeFileSync(app.exe, Buffer.from(readFileSync(EXE, "latin1").replace(pattern, old), "latin1"));
  await app.open();
  await app.call("setup.consent");
  const file = join(app.root, "data", "agent-dev", "shellrunner-agent.exe");
  const helper = () => (existsSync(file) ? readFileSync(file) : Buffer.alloc(0));
  await expect.poll(() => helper().equals(readFileSync(app.exe)), { timeout: 30_000 }).toBe(true);
  await expect.poll(keeperTerminal).toBeTruthy();
  const [before, kept] = [await app.call("background.status"), await keeperTerminal()];
  expect([await version(), before.host.version, before.keeper.version]).toEqual([old, old, old]);

  renameSync(app.exe, join(folder, "old.exe"));
  copyFileSync(EXE, app.exe);
  await release();
  await start();
  await button("Install").click();
  await app.restarted();
  await expect.poll(() => app.call("background.status").then((s) => s.host.version, () => ""), { timeout: 30_000 }).toBe(own);
  expect(await version()).toBe(own);
  await expect.poll(() => helper().equals(readFileSync(EXE)), { timeout: 30_000 }).toBe(true);
  const after = await app.call("background.status");
  expect([after.keeper.version, after.keeper.pid]).toEqual([old, before.keeper.pid]);
  expect((await keeperTerminal()).pid).toBe(kept.pid);
});
