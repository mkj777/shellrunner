import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { App, Computer } from "./app";
import { closeByMenu, parts } from "./parts";

const app = new App();
const { page, items, item, visible, dialog, settingsTab, firstStart, newWorkspace } = parts(app);

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  await firstStart();
  await app.call("workspace.create", { cwd: app.work, name: "Project" });
  await item("Project").click();
});

test.afterAll(async () => {
  await app.shutdown();
});

test("remote control is switched on in the settings and shows a QR code", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  await settingsTab("Devices");
  await expect(dialog().getByRole("switch", { name: "Sync automatically" })).not.toBeChecked();
  await expect(dialog().getByRole("switch", { name: "Agents of other computers" })).toBeChecked();
  await expect(dialog().getByRole("button", { name: "Compare…" })).toBeDisabled();
  const self = dialog().locator('[data-member="self"]');
  await self.getByTitle("Rename").click();
  await dialog().getByLabel("New name").fill("Desk");
  await dialog().getByLabel("New name").press("Enter");
  await expect(self.getByTitle("Rename")).toHaveText("Desk");
  const notice = dialog().locator("[data-tailscale]");
  await expect(notice).toContainText("Ready");
  await expect(notice.getByRole("button", { name: "About Tailscale" })).toHaveAccessibleDescription(/the iPhone app included/);
  const toggle = dialog().getByRole("switch", { name: "Remote control" });
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(dialog()).toContainText("Listening on 127.0.0.1:");
  await dialog().getByRole("button", { name: "Add a device" }).click();
  await expect(dialog().locator("[data-qr] svg")).toBeVisible();
  await expect(dialog()).toContainText("same Tailscale account");
  await dialog().getByRole("button", { name: "Done" }).click();
  await app.call("remote.enable", { on: false });
});

let other: Computer | undefined;

test.afterEach(async () => {
  await other?.stop();
  other = undefined;
});

test("another computer is shown as online and its terminals can be used", async () => {
  other = new Computer();
  await other.start();
  const first = await other.call<{ tab: string }>("workspace.create", { cwd: join(other.root, "work"), name: "over there" });
  await other.call("term.input", { tab: first.tab, data: "'first ' + 'message'\r", user: true });
  mkdirSync(join(other.root, "home", ".claude", "agents"), { recursive: true });
  writeFileSync(join(other.root, "home", ".claude", "CLAUDE.md"), "from the other computer");
  writeFileSync(join(other.root, "home", ".claude.json"), JSON.stringify({ mcpServers: { mac: { command: "/Users/me/tool" } } }));
  writeFileSync(join(other.root, "home", ".claude", "agents", "review.md"), "reviews");
  const { code } = await other.call<{ code: string }>("group.invite");
  const page = app.page;

  await other.call("computer.rename", { name: "MacBook" });
  await page.getByRole("button", { name: "Settings" }).click();
  await settingsTab("Devices");
  await dialog().getByRole("textbox", { name: "Pairing code" }).fill(code);
  await dialog().getByRole("button", { name: "Join group" }).click();
  await expect(dialog().locator("[data-connected]")).toContainText("Connected to");
  await expect.poll(async () => (await other!.call<any>("state")).peers[0]?.workspaces.length ?? 0).toBeGreaterThan(0);
  expect(app.read(".claude", "CLAUDE.md")).toBe("");

  const unit = (name: string) => dialog().locator("[data-unit]", { hasText: name });
  const group = (id: string) => dialog().locator(`[data-group="${id}"]`);
  const open = (name: string) => unit(name).getByRole("button").click();
  const take = (name: string) => dialog().getByRole("checkbox", { name: `Take ${name}`, exact: true });
  const choice = (name: string) => dialog().locator("[data-detail]").getByRole("button", { name, exact: true });
  const why = dialog().locator("[data-why]");
  const effect = dialog().locator("[data-effect]");
  const summary = dialog().locator("[data-summary]");
  const compareAgain = () => dialog().getByRole("button", { name: "Compare again" }).click();
  const applySelected = dialog().getByRole("button", { name: /^Apply selected/ });
  const applyAll = dialog().getByRole("button", { name: /^Apply all/ });

  await expect(dialog()).toContainText("Compare with MacBook");
  await expect(group("from")).toContainText("From MacBook");
  await expect(group("from").locator("[data-unit]", { hasText: "review.md" })).toHaveCount(1);
  await expect(group("cannot").locator("[data-unit]", { hasText: "mac" })).toHaveCount(1);
  await expect(unit("CLAUDE.md")).toContainText("New");
  await expect(dialog().locator("[data-chosen]")).toHaveCount(0);
  await expect(dialog().locator("[data-detail]")).toBeVisible();
  await expect(applySelected).toBeDisabled();
  await expect(applyAll).toBeEnabled();

  await dialog().getByRole("textbox", { name: "Search setup" }).fill("claude.md");
  await expect(dialog().locator("[data-unit]")).toHaveCount(1);
  await open("CLAUDE.md");
  await expect(why).toContainText("Only on MacBook");
  await expect(dialog().locator("[data-diff]")).toContainText("from the other computer");
  await expect(effect).toContainText("Stays as it is");
  await expect(choice("Use this computer's")).toHaveCount(0);
  await dialog().getByRole("textbox", { name: "Search setup" }).fill("");

  await open("mac");
  await expect(choice("Copy here")).toBeDisabled();
  await expect(why).toContainText("MacBook");

  await take("CLAUDE.md").click();
  await expect(unit("CLAUDE.md").locator("[data-chosen]")).toHaveText("Copy here");
  await expect(summary).toContainText("This computer: 1 changed");
  expect(app.read(".claude", "CLAUDE.md")).toBe("");
  await dialog().getByRole("button", { name: "Apply selected (1)" }).click();
  await expect.poll(() => app.read(".claude", "CLAUDE.md")).toBe("from the other computer");
  expect(app.read(".claude", "agents", "review.md")).toBe("");
  await expect(unit("CLAUDE.md")).toHaveCount(0);

  writeFileSync(join(app.home, ".claude", "CLAUDE.md"), "from the other computer\nonly on this one");
  await compareAgain();
  await expect(group("to").locator("[data-unit]", { hasText: "CLAUDE.md" })).toContainText("Changed");
  await open("CLAUDE.md");
  await expect(dialog().locator('[data-pane="here"]')).toContainText("only on this one");
  await expect(dialog().locator('[data-pane="there"]')).not.toContainText("only on this one");
  await expect(dialog().locator('[data-head="here"]')).toContainText("This computer · 1 line only here");

  await open("review.md");
  await choice("Delete on MacBook").click();
  await expect(effect).toContainText("Deletes it on MacBook");
  await expect(unit("review.md").locator("[data-chosen]")).toHaveText("Delete on MacBook");
  await expect(take("review.md")).toHaveAttribute("aria-checked", "mixed");
  await expect(summary).toContainText("1 deleted");
  await expect(summary).toContainText("Backups are kept");
  await dialog().getByRole("button", { name: "Apply selected (1)" }).click();
  await expect(unit("review.md")).toHaveCount(0);

  const theirNotes = join(other.root, "home", ".claude", "agents", "notes.md");
  writeFileSync(theirNotes, "notes");
  await compareAgain();
  await expect(unit("notes.md")).toHaveCount(1);
  await applyAll.click();
  await expect.poll(() => app.read(".claude", "agents", "notes.md")).toBe("notes");
  await expect(unit("notes.md")).toHaveCount(0);
  await expect(unit("CLAUDE.md")).toHaveCount(0);
  await dialog().getByRole("button", { name: /^Show identical/ }).click();
  await expect(unit("CLAUDE.md")).toHaveCount(1);

  rmSync(theirNotes);
  writeFileSync(join(app.home, ".claude", "CLAUDE.md"), "changed here");
  writeFileSync(join(other.root, "home", ".claude", "CLAUDE.md"), "changed there");
  const skill = (home: string) => join(home, ".claude", "skills", "pair");
  for (const home of [app.home, join(other.root, "home")]) {
    mkdirSync(skill(home), { recursive: true });
    writeFileSync(join(skill(home), "SKILL.md"), home);
  }
  writeFileSync(join(skill(join(other.root, "home")), "extra.md"), "only there");
  await compareAgain();
  await expect(group("decide").locator("[data-unit]", { hasText: "notes.md" })).toContainText("Deleted on MacBook");
  await expect(group("decide").locator("[data-unit]", { hasText: "CLAUDE.md" })).toContainText("Different on both");
  await expect(take("CLAUDE.md")).toHaveCount(0);
  await expect(applyAll).toBeDisabled();
  await expect(group("decide").locator('[data-unit="claude/skills/pair"]')).toHaveCount(1);
  await dialog().locator('[data-unit="claude/skills/pair"]').getByRole("button").click();
  await expect(dialog().locator('[data-entry="claude/skills/pair/extra.md"] [data-note]')).toHaveText("Only on MacBook");
  await open("CLAUDE.md");
  await choice("Use MacBook's").click();
  await expect(effect).toContainText("Replaces it here");
  await choice("Use MacBook's").click();
  await expect(effect).toContainText("Stays as it is");
  await expect(applySelected).toBeDisabled();

  await dialog().getByRole("button", { name: /^Not synced/ }).click();
  await expect(dialog()).toContainText("never synced");
  await dialog().getByRole("button", { name: "Close", exact: true }).first().click();

  const computers = page.getByRole("button", { name: "Computers", exact: true });
  const before = await page.locator("[data-ws]").count();
  await computers.click();
  await page.getByRole("menuitem", { name: "New workspace on MacBook" }).click();
  await expect(page.locator("[data-ws]")).toHaveCount(before + 1);
  await expect(page.locator("[data-title]")).toContainText("·");
  await closeByMenu(page.locator("[data-ws][data-active]"));
  await expect(page.locator("[data-ws]")).toHaveCount(before);
  await page.locator("[data-ws]", { hasText: "over there" }).click();
  await expect(visible().locator(".pane.term.visible .xterm")).toBeVisible();
  await app.type("'from here ' + (40 + 2)");
  const there = (await app.focused())!;
  expect(there.startsWith("@")).toBe(true);
  await app.expectScreen(there, "first message");
  const widthThere = async () => (await other!.call<any>("state")).tabs[first.tab].size[0];
  await expect.poll(widthThere).toBeGreaterThan(80);
  await app.type("'width ' + [Console]::WindowWidth");
  await app.expectScreen(there, `width ${await widthThere()}`);
  await app.expectScreen(there, "from here 42");

  await other.stop();
  await expect(async () => {
    await computers.click();
    try {
      await expect(page.getByRole("menuitem", { name: "MacBook · offline" })).toBeVisible({ timeout: 1000 });
    } finally {
      await page.keyboard.press("Escape");
    }
  }).toPass({ timeout: 10_000 });
  await expect(page.locator("[data-ws]", { hasText: "over there" })).toHaveCount(0);

  await page.getByRole("button", { name: "Settings" }).click();
  await settingsTab("Devices");
  const theirs = dialog().locator('[data-member="computer"]');
  await expect(dialog().locator("[data-member]").first()).toHaveAttribute("data-member", "self");
  await expect(dialog().getByRole("button", { name: "Compare…" })).toBeEnabled();
  await theirs.getByTitle("Rename").click();
  await dialog().getByLabel("New name").fill("Studio");
  await dialog().getByLabel("New name").press("Enter");
  await expect(theirs.getByTitle("Rename")).toHaveText("Studio");
  await expect(page.locator("[data-workspace-list-header]")).toBeVisible();
  await dialog().locator('[data-member="computer"]').getByRole("button", { name: "Remove" }).click();
  await expect(dialog().locator("[data-member]")).toHaveCount(1);
  await dialog().getByRole("button", { name: "Close" }).click();
  await expect(computers).toHaveCount(0);
  await expect(page.locator("[data-workspace-list-header]")).toBeVisible();
});

test("the computer that shows the code says who connected and can use that one too", async () => {
  other = new Computer();
  await other.start();
  await other.call("workspace.create", { cwd: join(other.root, "work"), name: "came to me" });
  const page = app.page;
  await page.getByRole("button", { name: "Settings" }).click();
  await settingsTab("Devices");
  const access = dialog().getByRole("switch", { name: "Remote control" });
  if (!(await access.isChecked())) await access.click();
  await dialog().getByRole("button", { name: "Add a device" }).click();
  const code = (await dialog().locator("[data-code]").innerText()).replace(/\s/g, "");
  await other.call("group.join", { code });
  await expect(dialog().locator("[data-connected]")).toContainText("Connected to");
  await dialog().getByRole("button", { name: "Close", exact: true }).first().click();
  await expect(page.locator("[data-ws]", { hasText: "came to me" })).toBeVisible();
});

test("the screens of another computer show live in a window of their own until it is closed", async () => {
  other = new Computer();
  await other.start();
  await other.call("computer.rename", { name: "Studio" });
  const { code } = await app.call<{ code: string }>("group.invite");
  await other.call("group.join", { code });
  const page = app.page;
  const close = dialog().getByRole("button", { name: "Close", exact: true }).first();
  await close.click({ timeout: 5_000 }).catch(() => {});
  await page.getByRole("button", { name: "Computers", exact: true }).click();
  await page.getByRole("menuitem", { name: "Show screens on Studio" }).click();
  await expect(dialog()).toContainText("Show the screens of Studio?");
  expect(other.log()).not.toContain("shows its screens");
  await dialog().getByRole("button", { name: "Show video feed" }).click();

  const feed = () => app.web("http://localhost:1430/screens.html");
  await expect(() => void feed()).toPass();
  const screens = feed().getByRole("img");
  await expect(screens).toHaveCount(2);
  const color = () => screens.first().evaluate((c) => (c as HTMLCanvasElement).getContext("2d")!.getImageData(10, 10, 1, 1).data.join());
  const first = await color();
  await expect.poll(color).not.toBe(first);
  const second = await color();
  await expect.poll(color).not.toBe(second);
  await feed().getByRole("button", { name: "Screen 2" }).click();
  await expect(screens).toHaveCount(1);
  await page.waitForTimeout(1_500);
  await feed().getByRole("button", { name: "All screens" }).click();
  await expect(screens).toHaveCount(2);
  const third = await color();
  await expect.poll(color).not.toBe(third);

  app.closeTitled("Screens of Studio");
  await expect.poll(() => other!.log(), { timeout: 20_000 }).toContain("shows its screens no more");
});

test("everything comes back after the session host restarts", async () => {
  const before = await app.state();
  const names = before.workspaces.filter((w: any) => !w.id.startsWith("@")).map((w: any) => w.name);
  const kept = await app.call("background.status");
  await app.call("background.restart_host");
  await app.closeWindow();
  await app.open();
  await expect(items()).toHaveCount(names.length);
  await item("Project").click();
  await app.expectScreen(await app.focused(), "work>");
  const after = await app.call("background.status");
  expect(after.keeper.pid).toBe(kept.keeper.pid);
  expect(after.host.pid).not.toBe(kept.host.pid);
});

test("without a running Tailscale no device can be connected, and it says why", async () => {
  await app.call("background.restart_host");
  await app.closeWindow();
  process.env.SHELLRUNNER_TAILSCALE = "missing";
  try {
    await app.open();
    await expect(page().locator("[data-ws]").first()).toBeVisible();
    await expect.poll(() => app.focused()).toBeTruthy();
    await expect(dialog()).toHaveCount(0);
    await page().getByRole("button", { name: "Settings" }).click();
    await settingsTab("Devices");
    const notice = dialog().locator("[data-tailscale]");
    await expect(notice).toContainText("install Tailscale on this computer");
    await expect(notice.getByRole("button", { name: "Copy command" })).toBeVisible();
    await expect(dialog().getByRole("button", { name: "Add a device" })).toBeDisabled();
  } finally {
    delete process.env.SHELLRUNNER_TAILSCALE;
  }
});

test("Quit ends the window, both background processes and every terminal", async () => {
  await page().keyboard.press("Escape");
  await expect(dialog()).toHaveCount(0);
  await newWorkspace();
  const status = await app.call("background.status");
  const pids: number[] = [app.pid, status.host.pid, status.keeper.pid, ...status.keeper.terminals.map((t: any) => t.pid)];
  expect(pids.length).toBeGreaterThan(3);
  const runs = (pid: number) => {
    try {
      return process.kill(pid, 0);
    } catch {
      return false;
    }
  };
  expect(pids.filter(runs)).toEqual(pids);
  await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "quit" }));
  await dialog().getByRole("button", { name: "Quit" }).click();
  await expect.poll(() => pids.filter(runs), { timeout: 20_000 }).toEqual([]);
});
