import { mkdirSync, writeFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { join } from "node:path";
import { App, Computer } from "./app";

const app = new App();
const page = () => app.page;
const items = () => page().locator(".ws-list .ws-item");
const item = (name: string | RegExp) => items().filter({ hasText: name });
const visible = () => page().locator(".ws-stage.visible");
const tabs = () => visible().locator(".tab");
const dialog = () => page().locator(".dialog");

/** Opens a workspace and returns its terminal once it has the focus. */
async function newWorkspace(): Promise<string> {
  const before = await app.focused();
  await page().getByRole("button", { name: "New workspace" }).click();
  await expect.poll(() => app.focused()).not.toBe(before);
  return app.focused();
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
});

test.afterAll(async () => {
  await app.shutdown();
});

test("a first start says what changes and touches nothing before consent", async () => {
  await expect(dialog()).toContainText("What shellrunner changes");
  await dialog().getByRole("button", { name: "Not now" }).click();
  expect(app.read(".claude", "settings.json")).toBe("");
  await page().getByRole("button", { name: "Settings" }).click();
  await dialog().getByRole("button", { name: "Set up" }).click();
  await dialog().getByRole("button", { name: "Apply changes" }).click();
  await expect.poll(() => app.read(".claude", "settings.json")).toContain("agent hook");
});

test("limits of every account show with a weekly forecast", async () => {
  await expect(page().locator(".card")).toHaveCount(2);
  await expect(page().locator(".card").first()).toContainText("41%");
  await expect(page().locator(".limits-note")).toContainText("room to spare");
});

test("a new terminal runs PowerShell and takes input", async () => {
  await app.call("settings.set", { startDir: app.work });
  const tab = await newWorkspace();
  await expect(item("work")).toHaveClass(/active/);
  await app.expectScreen(tab, "work>");
  await app.type('"sum=$(40+2)"');
  await app.expectScreen(tab, "sum=42");
});

test("terminals outlive the window with their scrollback", async () => {
  const tab = await app.focused();
  await app.closeWindow();
  await app.open();
  await app.expectScreen(tab, "sum=42");
  await app.type('"still=$(6*7)"');
  await app.expectScreen(tab, "still=42");
});

test("workspaces are renamed, pinned and closed", async () => {
  await item("work").dblclick();
  await page().locator(".ws-list input.rename").fill("Project");
  await page().keyboard.press("Enter");
  await expect(item("Project")).toBeVisible();
  await item("Project").click({ button: "right" });
  await page().getByRole("menuitem", { name: "Pin" }).click();
  await expect(items().first()).toContainText("Project");
  await expect(item("Project").locator(".pin")).toBeVisible();
  const count = await items().count();
  await page().getByRole("button", { name: "New workspace" }).click();
  await expect(items()).toHaveCount(count + 1);
  await items().last().hover();
  await items().last().locator(".ws-close").click();
  await expect(items()).toHaveCount(count);
});

test("closing a workspace with a running agent asks first", async () => {
  const tab = await newWorkspace();
  const count = await items().count();
  await app.expectScreen(tab, ">");
  await app.type('$Host.UI.RawUI.WindowTitle = "$([char]0x2733) review"');
  await expect(tabs().locator(".claude-ico")).toBeVisible();
  await items().last().hover();
  await items().last().locator(".ws-close").click();
  await expect(dialog()).toContainText("An agent is still running there");
  await dialog().getByRole("button", { name: "Cancel" }).click();
  await expect(items()).toHaveCount(count);
  await items().last().hover();
  await items().last().locator(".ws-close").click();
  await dialog().getByRole("button", { name: "Close", exact: true }).last().click();
  await expect(items()).toHaveCount(count - 1);
});

test("panes split, resize their terminals and keep detached ones running", async () => {
  await item("Project").click();
  const first = await app.focused();
  await app.type('"cols=$($Host.UI.RawUI.WindowSize.Width)"');
  const before = await app.number(first, /cols=(\d+)/);
  await visible().getByRole("button", { name: "Split right" }).click();
  await expect(visible().locator(".group")).toHaveCount(2);
  await expect.poll(() => app.focused()).not.toBe(first);
  const second = await app.focused();
  await app.expectScreen(second, ">");
  await app.type('"second=$(1+1)"');
  await app.expectScreen(second, "second=2");
  await page().locator(`.term[data-tab="${first}"]`).click();
  await app.type('"now=$($Host.UI.RawUI.WindowSize.Width)"');
  expect(await app.number(first, /now=(\d+)/)).toBeLessThan(before);

  await visible().locator(`.tab[data-tab-id="${second}"]`).click({ button: "right" });
  await page().getByRole("menuitem", { name: "Detach, keeps running" }).click();
  await expect(visible().locator(".group")).toHaveCount(1);
  await expect(page().locator(".detached .ws-item")).toHaveCount(1);
  await page().locator(".detached .ws-item").click();
  await expect(tabs()).toHaveCount(2);
  await app.expectScreen(second, "second=2");
});

test("a browser tab sits next to the terminal and takes links", async () => {
  await visible().getByRole("button", { name: "Open browser" }).click();
  const bar = visible().locator(".pane.browser.visible .b-url");
  await bar.fill(`${app.url}/page/one`);
  await bar.press("Enter");
  await expect(tabs().filter({ hasText: "Test page" })).toBeVisible();
  const first = (await app.state()).workspaces[0].root.tabs[0];
  await app.call("tab.link", { tab: first, url: `${app.url}/page/two` });
  await expect(bar).toHaveValue(`${app.url}/page/two`);
  const pane = visible().locator(".pane.browser.visible");
  const loaded = async (path: string) => {
    await expect(() => app.web(`${app.url}${path}`)).toPass();
    await app.web(`${app.url}${path}`).waitForLoadState("load");
  };
  await loaded("/page/two");
  await pane.getByRole("button", { name: "Back" }).click();
  await loaded("/page/one");
  await expect(bar).toHaveValue(`${app.url}/page/one`);
  await pane.getByRole("button", { name: "Forward" }).click();
  await expect(bar).toHaveValue(`${app.url}/page/two`);

  await expect(() => app.web(`${app.url}/page/two`)).toPass();
  const site = app.web(`${app.url}/page/two`);
  await site.waitForLoadState("load");
  await site.evaluate(() => ((window as any).marked = true));
  await pane.getByRole("button", { name: "Reload" }).click();
  await expect.poll(() => site.evaluate(() => (window as any).marked ?? false).catch(() => true)).toBe(false);
  await site.waitForLoadState("load");

  const reached = await site.evaluate(async () => {
    const tauri = (window as any).__TAURI_INTERNALS__;
    if (!tauri) return "no bridge";
    try {
      await tauri.invoke("host_send", { message: { id: 1, method: "state" } });
      return "allowed";
    } catch {
      return "refused";
    }
  });
  expect(reached).not.toBe("allowed");

  await visible().locator(".pane.browser.visible").getByRole("button", { name: "Close browser" }).click();
  await expect(visible().locator(".pane.browser")).toHaveCount(0);
});

test("a terminal that rings in another workspace gets a red number", async () => {
  await item("Project").click();
  await visible().locator(".tab").first().click();
  const tab = await app.focused();
  await app.type("Start-Sleep 3; [Console]::Write([char]7)");
  await newWorkspace();
  await expect(item("Project").locator(".badge")).toHaveText("1");
  await item("Project").click();
  await page().locator(`.term[data-tab="${tab}"]`).click();
  await expect(item("Project").locator(".badge")).toHaveCount(0);
});

test("accounts can be renamed, hidden and added", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  const name = dialog().getByRole("textbox", { name: "Name of .claude2" });
  await name.fill("Team");
  await name.press("Enter");
  await expect(page().locator(".card").filter({ hasText: "Team" })).toBeVisible();
  await dialog().getByRole("checkbox", { name: "Show .claude2" }).uncheck();
  await expect(page().locator(".card")).toHaveCount(1);
  await dialog().getByRole("button", { name: "Add account" }).click();
  await dialog().getByRole("textbox", { name: "Account name" }).fill("Work");
  await dialog().getByRole("button", { name: "Add and log in" }).click();
  await expect(item(/^\s*Work\s*$/)).toHaveClass(/active/);
  await app.expectScreen(await app.focused(), "FAKE CLAUDE");
});

test("remote access is switched on in the settings and shows a QR code", async () => {
  await page().getByRole("button", { name: "Settings" }).click();
  const toggle = dialog().getByRole("checkbox", { name: "Remote access" });
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  await expect(dialog()).toContainText("Listening on 127.0.0.1:");
  await dialog().getByRole("button", { name: "Pair a device" }).click();
  await expect(dialog().locator(".qr svg")).toBeVisible();
  await dialog().getByRole("button", { name: "Done" }).click();
  await app.call("remote.enable", { on: false });
});

test("another computer is shown as online and its terminals can be used", async () => {
  const other = new Computer();
  await other.start();
  await other.call("workspace.create", { cwd: join(other.root, "work"), name: "over there" });
  await other.call("remote.enable", { on: true });
  const { url } = await other.call<{ url: string }>("remote.pair");
  const page = app.page;

  await page.getByRole("button", { name: "Settings" }).click();
  await dialog().getByRole("textbox", { name: "Pairing link" }).fill(url);
  await dialog().getByRole("button", { name: "Add computer" }).click();
  await expect(dialog().locator(".computer")).toContainText("online");
  await other.call("sync.enable", { on: true });
  mkdirSync(join(other.root, "home", ".claude"), { recursive: true });
  writeFileSync(join(other.root, "home", ".claude", "CLAUDE.md"), "from the other computer");
  writeFileSync(join(other.root, "home", ".claude.json"), JSON.stringify({ mcpServers: { mac: { command: "/Users/me/tool" } } }));
  await dialog().getByRole("checkbox", { name: "Sync setup" }).check();
  await expect.poll(() => app.read(".claude", "CLAUDE.md")).toBe("from the other computer");
  await expect(dialog().locator(".sync-note")).toContainText("mcp/mac");
  await dialog().getByRole("button", { name: "Close" }).click();

  const head = page.locator(".peer-head");
  await expect(head.locator(".dot.green")).toBeVisible();
  const before = await page.locator(".ws-list .ws-item").count();
  await head.getByRole("button", { name: "New workspace there" }).click();
  await expect(page.locator(".ws-list .ws-item")).toHaveCount(before + 1);
  await expect(page.locator(".ws-title")).toContainText("·");
  await page.locator(".ws-list .ws-item.active").hover();
  await page.locator(".ws-list .ws-item.active").getByRole("button", { name: "Close" }).click();
  await expect(page.locator(".ws-list .ws-item")).toHaveCount(before);
  await page.locator(".ws-item", { hasText: "over there" }).click();
  await expect(visible().locator(".pane.term.visible .xterm")).toBeVisible();
  await app.type("'from here ' + (40 + 2)");
  const there = (await app.focused())!;
  expect(there.startsWith("@")).toBe(true);
  await app.expectScreen(there, "from here 42");

  await other.stop();
  await expect(head.locator(".dot.grey")).toBeVisible({ timeout: 10_000 });
  await expect(head).toContainText("offline");
  await expect(head).toHaveAttribute("title", /last seen/);
  await expect(page.locator(".ws-item", { hasText: "over there" })).toHaveCount(0);

  await page.getByRole("button", { name: "Settings" }).click();
  await dialog().locator(".computer").getByRole("button", { name: "Remove" }).click();
  await expect(dialog().locator(".computer")).toHaveCount(0);
  await dialog().getByRole("button", { name: "Close" }).click();
  await expect(head).toHaveCount(0);
});

test("everything comes back after the session host restarts", async () => {
  const before = await app.state();
  const names = before.workspaces.map((w: any) => w.name);
  await app.call("host.shutdown");
  await app.closeWindow();
  await app.open();
  await expect(items()).toHaveCount(names.length);
  await item("Project").click();
  await app.expectScreen(await app.focused(), "work>");
});
