import { expect, test } from "@playwright/test";
import { App } from "./app";

const app = new App();
const page = () => app.page;
const dialog = () => page().locator("[data-dialog]");
const button = (name: string) => dialog().getByRole("button", { name, exact: true });
const visible = () => page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:window|is_visible", { label: "main" }));
const stored = (key: string) => page().evaluate((k) => localStorage.getItem(k), key);

/** Answers the calls of the updater as a release 9.9.9 would; `install` fails if it is given an error. */
async function release(install?: string) {
  const calls: string[] = [];
  const { keeper } = await app.call("background.status");
  const updater = "http://ipc.localhost/plugin%3Aupdater%7C*";
  await page().unroute(updater).catch(() => {});
  await page().route(updater, (route) => {
    const headers = { "access-control-allow-origin": "*", "access-control-allow-headers": "*", "access-control-expose-headers": "*" };
    if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers });
    const name = decodeURIComponent(new URL(route.request().url()).pathname).split("|")[1];
    calls.push(name);
    const answer = { check: { rid: 9001, currentVersion: "0.0.1", version: "9.9.9", rawJson: { keeper_protocol: keeper.protocol } }, download: 9002 }[name] ?? null;
    const failed = name === "install" && install;
    return route.fulfill({ status: 200, headers: { ...headers, "tauri-response": failed ? "error" : "ok" }, contentType: "application/json", body: JSON.stringify(failed || answer) });
  });
  return calls;
}

/** What the window does at its start in a release build. */
const start = () => page().evaluate(async () => void (await import("/src/app/updates.ts" as string)).returnToUpdate(Promise.resolve()));

const terminal = async () => Object.keys((await app.state()).tabs)[0];
const keeperTerminal = async () => (await app.call("background.status")).keeper.terminals[0];

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
});

test.afterAll(async () => {
  await app.shutdown();
});

test("the question put off waits for the setup dialog, and no question answers another", async () => {
  await expect(dialog()).toContainText("What shellrunner changes");
  const calls = await release();
  await page().evaluate(() => localStorage.setItem("shellrunner.update.later", "9.9.9"));
  await start();
  await expect(page().getByText("shellrunner 9.9.9 is ready")).toBeVisible();
  await expect(dialog()).toContainText("What shellrunner changes");
  await expect.poll(terminal).toBeTruthy();
  for (let i = 0; i < 2; i++) await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "quit" }));
  await expect(dialog()).toContainText("Quit shellrunner?");
  await button("Cancel").click();
  await expect(dialog()).toContainText("What shellrunner changes");
  expect(await stored("shellrunner.setup.skipped")).toBeNull();
  await button("Not now").click();
  await expect(dialog()).toContainText("Restart for 9.9.9?");
  await expect(button("Restart window")).toBeVisible();
  await expect(button("Restart everything")).toBeVisible();
  await page().keyboard.press("Escape");
  await expect(dialog()).toHaveCount(0);
  expect(await stored("shellrunner.update.later")).toBe("9.9.9");
  expect(calls).not.toContain("install");
});

test("a failed install leaves a working window and can be tried again", async () => {
  const calls = await release("no space left");
  const before = await app.call("background.status");
  await page().getByRole("button", { name: "Restart", exact: true }).click();
  await button("Restart everything").click();
  await expect(page().getByText("Update failed: no space left")).toBeVisible({ timeout: 20_000 });
  expect(calls).toEqual(["install"]);
  await expect.poll(() => app.call("background.status").then((s) => s.host.pid, () => before.host.pid), { timeout: 20_000 }).not.toBe(before.host.pid);
  await page().getByRole("button", { name: "Restart", exact: true }).click();
  await expect(dialog()).toContainText("Restart for 9.9.9?");
  await page().keyboard.press("Escape");
  expect(await stored("shellrunner.show")).toBeNull();
});

test("a window that started hidden shows itself after Restart window, and terminals stay", async () => {
  await app.closeWindow();
  await app.open(["--hidden"]);
  expect(await visible()).toBe(false);
  await release();
  await expect.poll(keeperTerminal).toBeTruthy();
  const kept = await keeperTerminal();
  await start();
  await button("Restart window").click();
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
