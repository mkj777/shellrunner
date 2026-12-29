import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { App, EXE } from "./app";
import { parts } from "./parts";

const app = new App();
const { page, item, dialog, accounts, settingsTab, firstStart } = parts(app);

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  await firstStart();
});

test.afterAll(async () => {
  await app.shutdown();
});

test("accounts can be renamed, hidden and added", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Accounts & agents");
  const name = dialog().getByRole("textbox", { name: "Name of .claude2" });
  await name.fill("Team");
  await name.press("Enter");
  await expect(accounts().filter({ hasText: "Team" })).toHaveCount(1);
  await dialog().getByRole("switch", { name: "Show .claude2" }).click();
  await expect(accounts()).toHaveCount(2);
  await dialog().getByRole("button", { name: "Add account" }).click();
  await dialog().getByRole("textbox", { name: "Account name" }).fill("Work");
  await dialog().getByRole("button", { name: "Add and log in" }).click();
  await expect(item(/^\s*Work\s*$/)).toHaveAttribute("data-active");
  await app.expectScreen(await app.focused(), "FAKE CLAUDE");
});

test("a main account can be chosen and keeps a reserve", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Accounts & agents");
  await expect(dialog().getByRole("combobox", { name: "Reserve" })).toHaveCount(0);
  await dialog().getByRole("combobox", { name: "Main account" }).click();
  await page().getByRole("option", { name: "Claude 1" }).click();
  await expect(dialog().getByRole("combobox", { name: "Reserve" })).toContainText("25 %");
  await dialog().getByRole("combobox", { name: "Reserve" }).click();
  await page().getByRole("option", { name: "10 %" }).click();
  await expect(dialog().getByRole("combobox", { name: "Reserve" })).toContainText("10 %");
  await dialog().getByRole("combobox", { name: "Main account" }).click();
  await page().getByRole("option", { name: "None" }).click();
  await expect(dialog().getByRole("combobox", { name: "Reserve" })).toHaveCount(0);
  await page().keyboard.press("Escape");
});

test("another Codex account is added and logs in with its own folder", async () => {
  const shown = await accounts().count();
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Accounts & agents");
  await dialog().getByRole("button", { name: "Add account" }).click();
  await dialog().getByRole("textbox", { name: "Account name" }).fill("Drawing");
  await dialog().getByRole("button", { name: /Codex/ }).click();
  await dialog().getByRole("button", { name: "Add and log in" }).click();
  await expect(item(/^\s*Drawing login\s*$/)).toHaveAttribute("data-active");
  const tab = await app.focused();
  await app.expectScreen(tab, "FAKE CODEX login");
  const folder = readdirSync(app.home).find((d) => d.startsWith(".codex") && d !== ".codex")!;
  await expect.poll(async () => (await app.screen(tab)).replace(/\s/g, "")).toContain(`\\home\\${folder}`);
  writeFileSync(join(app.home, folder, "auth.json"), JSON.stringify({ tokens: { access_token: "test", account_id: "other" } }));
  await expect(accounts()).toHaveCount(shown + 1, { timeout: 30_000 });
});

test("the model overview names a model per task, and a change of one's own can be undone", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Models");
  const review = dialog().locator('[data-model-row="review"]');
  const catalog = JSON.parse(readFileSync("models/catalog.json", "utf8"));
  const picks: { model: string }[] = catalog.tasks.find((t: { id: string }) => t.id === "review").picks;
  const names: string[] = picks.map((p) => catalog.models.find((m: { id: string }) => m.id === p.model).name);
  await expect(review).toContainText(new RegExp(names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")));
  await review.getByRole("button", { name: "Review" }).click();
  await review.getByRole("button", { name: "Change for me" }).click();
  await review.getByLabel("Note").fill("Mine");
  await review.getByRole("button", { name: "Save" }).click();
  await expect(review.getByText("Yours").first()).toBeVisible();
  await expect(review).toContainText("Mine");
  await review.getByRole("button", { name: "Undo my change" }).click();
  await expect(review.getByText("Yours")).toHaveCount(0);
  await dialog().getByRole("button", { name: "Close", exact: true }).click();
  await expect(dialog()).toHaveCount(0);
});

test("every tab of the settings is one click away, and an info mark explains its row", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  await expect(dialog().getByRole("tab")).toHaveText([/General/, /Accounts & agents/, /Models/, /Devices/, /Keyboard shortcuts/, /Workflow/, /Advanced/]);
  await expect(dialog().getByRole("tab", { name: "General" })).toBeFocused();
  await expect(dialog().locator("[data-mcp]")).toHaveCount(0);
  await expect(dialog().locator("[data-background]")).toContainText("shellrunner UI");
  await expect(dialog().locator("[data-background]")).toContainText("Terminal keeper");
  await settingsTab("Keyboard shortcuts");
  await expect(dialog().getByText("Ctrl+,", { exact: true })).toBeVisible();
  await settingsTab("Workflow");
  await expect(dialog().getByRole("listitem").and(page().locator('[data-step="idea"]'))).toContainText("You");
  await settingsTab("Advanced");
  await expect(dialog().locator("[data-background]")).toHaveCount(0);
  const info = dialog().getByRole("button", { name: "About Lean terminals" });
  await expect(info).toHaveAccessibleDescription(/shared ones only/);
  await info.hover();
  await expect(page().getByText("shared ones only").filter({ visible: true })).toBeVisible();
  await dialog().getByRole("tab", { name: "General" }).focus();
  await page().keyboard.press("ArrowDown");
  await expect(dialog().getByRole("tabpanel", { name: "Accounts & agents" })).toBeVisible();
  await settingsTab("Accounts & agents");
  await expect(dialog().locator("[data-approvals]")).toHaveCount(0);
  await dialog().getByRole("button", { name: "Close", exact: true }).click();
  await expect(dialog()).toHaveCount(0);
});

test("the CPU limit holds for the terminals and not for the window and the host", async () => {
  const made = await app.call<{ workspace: string; tab: string }>("workspace.create", { cwd: app.root });
  const status = await app.call("background.status");
  const shell = status.keeper.terminals.find((t: { tab: string }) => t.tab === made.tab).pid;
  const read = (pid: number) => {
    const script = `$p = Get-Process -Id ${pid}; "$($p.PriorityClass) $([long]$p.ProcessorAffinity)"`;
    return execFileSync("powershell", ["-NoProfile", "-Command", script]).toString().trim();
  };
  const { cpuAll } = (await app.state()).settings;
  const free = `Normal ${2 ** cpuAll - 1}`;
  expect(read(app.pid)).toBe(free);
  expect(read(status.host.pid)).toBe(free);

  await page().getByRole("button", { name: "Settings" }).click();
  const choose = async (text: string) => {
    await dialog().getByRole("combobox", { name: "CPU limit" }).click();
    await page().getByRole("option", { name: text, exact: true }).click();
  };
  await choose(`1 of ${cpuAll} threads`);
  await expect.poll(() => read(shell)).toBe("BelowNormal 1");
  expect(read(app.pid)).toBe(free);
  expect(read(status.host.pid)).toBe(free);
  await choose("Off");
  await expect.poll(() => read(shell)).toBe(free);
  await page().keyboard.press("Escape");
  await app.call("settings.set", { cpuLimit: true, cpuThreads: 0 });
  await app.call("workspace.close", { workspace: made.workspace });
});

test("the sidebar shows how busy the computer is and which workspace needs what", async () => {
  const made = await app.call<{ workspace: string; tab: string }>("workspace.create", { cwd: app.root, name: "Busy" });
  const load = page().locator("[data-load]");
  await expect(load).toContainText(/CPU\s*\d+%/);
  await expect(load).toContainText(/MEM\s*\d+%/);
  await load.hover();
  const details = page().locator("[data-load-details]");
  await expect(details).toContainText("Terminals");
  await expect(details).toContainText(/free of \d/);
  await page().mouse.move(600, 300);
  await expect(details).toHaveCount(0);
  const busy = async () => (await app.call("load.get", { details: true })).terminals.workspaces.find((w: { id: string }) => w.id === made.workspace);
  await expect.poll(async () => (await busy())?.memory ?? 0).toBeGreaterThan(5_000_000);
  await expect.poll(async () => (await busy())?.cpu ?? null, { intervals: [1000] }).not.toBeNull();
  await app.call("workspace.close", { workspace: made.workspace });
});

test("a call Claude Code blocked is shown in full and denied in the window", async () => {
  const made = await app.call<{ workspace: string; tab: string }>("workspace.create", { cwd: app.root });
  const input = join(app.root, "blocked.json");
  writeFileSync(
    input,
    JSON.stringify({ hook_event_name: "PermissionDenied", session_id: "s1", tool_name: "Bash", tool_input: { command: "git push --force origin main" }, cwd: app.root, reason: "[Git Destructive]" }),
  );
  await app.call("term.input", { tab: made.tab, data: `Get-Content '${input}' | & '${EXE}' agent hook\r`, user: true });
  await page().locator("[data-calls-bar]").click();
  const entry = dialog().locator('[data-call="blocked"]');
  await expect(entry).toContainText("Blocked by auto mode: Bash");
  await expect(entry).toContainText("git push --force origin main");
  await expect(entry).toContainText("[Git Destructive]");
  await expect(entry.getByRole("button", { name: "Approve once" })).toBeEnabled();
  await entry.getByRole("button", { name: "Deny" }).click();
  await expect(dialog()).toHaveCount(0);
  await expect(page().locator("[data-calls-bar]")).toHaveCount(0);
  const said = async () => (await app.call<{ text: string }>("term.text", { tab: made.tab, lines: 200 })).text;
  await expect.poll(said, { message: "the hook tells the agent" }).toContain("The user said no in shellrunner");
  await app.call("workspace.close", { workspace: made.workspace });
});
