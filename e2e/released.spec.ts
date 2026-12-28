import { expect, test } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { App, Line } from "./app";

/** The program of the last release, which the CI unpacks. */
const RELEASED = process.env.SHELLRUNNER_RELEASED ?? "";

const app = new App();
const page = () => app.page;
const dialog = () => page().locator("[data-dialog]");
const trouble = () => page().locator("[data-trouble]");
const status = () => app.call("background.status");
const pids = (terminals: { tab: string; pid: number }[]) => Object.fromEntries(terminals.map((t) => [t.tab, t.pid]));

let keeper: Line;
let tabs: string[];
let before: Record<string, any>;

/** Stops a process where it is: its pipe stays, but it answers nobody. */
function halt(pid: number) {
  const type = `Add-Type -Namespace N -Name T -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr h);'`;
  execFileSync("powershell", ["-NoProfile", "-Command", `${type}; exit [N.T]::NtSuspendProcess((Get-Process -Id ${pid}).Handle)`]);
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  test.setTimeout(120_000);
  expect(existsSync(RELEASED), "SHELLRUNNER_RELEASED names the program of the last release").toBe(true);
  app.accounts = false;
  app.extra = { SHELLRUNNER_RELEASE_FOLDERS: "1" };
  await app.setup(async () => {
    const env = app.environment();
    const endpoint = execFileSync(RELEASED, ["endpoint"], { env }).toString().trim();
    spawn(RELEASED, ["host"], { env, stdio: "ignore" });
    const host = await Line.open(endpoint);
    await host.call("hello", { protocol: 3, client: "window" });
    for (let i = 0; i < 4; i++) await host.call("workspace.create", { cwd: app.work });
    tabs = Object.keys((await host.call("state")).tabs);
    keeper = await Line.open(endpoint.replace("shellrunner-", "shellrunner-keeper-"));
    // The shells answer once the host has told them where the cursor is.
    const [plain, long, full, other] = tabs;
    keeper.type(plain, "$kept = 'kept-value'\r");
    keeper.type(long, `1..20000 | % { "$_ ${"x".repeat(110)}" }; $kept = 'kept-value'\r`);
    keeper.type(full, `$e=[char]27; Write-Host -NoNewline "$e[?1049h$e[2J$e[3;5HFULL-SCREEN$('-UI')"; Start-Sleep 600\r`);
    keeper.type(other, "$kept = 'kept-value'\r");
    const shown = async (tab: string) => (await host.call("term.text", { tab, lines: 20 })).text.replace(/\s+/g, "");
    const ready = async () => {
      const [a, b, c, d] = await Promise.all([plain, long, full, other].map(shown));
      return [a, d].every((text) => /kept-value'.*>$/.test(text)) && /20000x+/.test(b) && b.endsWith(">") && c.includes("FULL-SCREEN-UI");
    };
    await expect.poll(ready, { timeout: 60_000, message: "waiting for the shells to have run their lines" }).toBe(true);
    before = await host.call("background.status");
    host.close();
  });
});

test.afterAll(async () => {
  keeper?.close();
  await app.shutdown();
});

test("the new version goes on with the terminals of the last release", async () => {
  const own = await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("host_version"));
  expect(before.host.version).not.toBe(own);
  expect(before.keeper.version).toBe(before.host.version);
  await expect.poll(() => status().then((s) => s.host.version, () => ""), { timeout: 30_000 }).toBe(own);
  await expect(trouble()).toHaveCount(0);
  const after = await status();
  expect(after.error).toBeNull();
  expect([after.keeper.version, after.keeper.pid]).toEqual([before.keeper.version, before.keeper.pid]);
  expect(pids(after.keeper.terminals)).toEqual(pids(before.keeper.terminals));
  await expect(page().locator("[data-ws]")).toHaveCount(4);
  await dialog().getByRole("button", { name: "Not now" }).click();
  const [plain, long, full, other] = tabs;
  for (const tab of [plain, long, other]) {
    const { workspaces } = await app.state();
    await page().locator(`[data-ws="${workspaces.find((w: any) => JSON.stringify(w.root).includes(`"${tab}"`)).id}"]`).click();
    await expect.poll(() => app.focused()).toBe(tab);
    await app.type("echo got=$kept");
    await app.expectScreen(tab, "got=kept-value");
  }
  expect((await app.call("term.text", { tab: full })).text).toContain("FULL-SCREEN-UI");
});

test("a terminal keeper of the last release that hangs is named, with a way out", async () => {
  test.setTimeout(120_000);
  const { host } = await status();
  await app.call("host.shutdown");
  await app.closeWindow();
  halt(before.keeper.pid);
  await app.open();
  await expect(page().locator('[data-trouble="stuck"]')).toContainText("not responding", { timeout: 20_000 });
  await expect(page().locator("[data-ws]")).toHaveCount(4);
  expect((await status()).host.pid).not.toBe(host.pid);
  if (await dialog().count()) await dialog().getByRole("button", { name: "Not now" }).click();
  await trouble().getByRole("button", { name: "Restart everything" }).click();
  await dialog().getByRole("button", { name: "Restart everything" }).click();
  await app.restarted();
  await expect.poll(() => status().then((s) => s.keeper.terminals?.length, () => 0), { timeout: 30_000 }).toBe(4);
  const after = await status();
  expect(after.keeper.pid).not.toBe(before.keeper.pid);
  expect(after.keeper.version).toBe(after.host.version);
  await expect(trouble()).toHaveCount(0);
  await expect(page().locator("[data-ws]")).toHaveCount(4);
});
