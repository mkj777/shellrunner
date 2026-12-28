import { execFileSync } from "node:child_process";
import { copyFileSync, readdirSync, readFileSync, mkdirSync, rmSync, writeFileSync, realpathSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { join } from "node:path";
import { App, Computer, EXE } from "./app";

const app = new App();
const page = () => app.page;
const items = () => page().locator("[data-ws-list] [data-ws]");
const item = (name: string | RegExp) => items().filter({ has: page().locator("[data-ws-name]", { hasText: name }) });
/** Where plus puts a workspace once "Project" is pinned. */
const newest = () => items().nth(1);
const visible = () => page().locator("[data-stage][data-visible]");
const tabs = () => visible().getByRole("tab");
const dialog = () => page().locator("[data-dialog]");
const accounts = () => page().locator("[data-account]");
const settingsTab = (name: string) => dialog().getByRole("tab", { name }).click();

/** Opens a workspace and returns its terminal once it has the focus. */
async function newWorkspace(): Promise<string> {
  const known = Object.keys((await app.state()).tabs);
  await page().getByRole("button", { name: "New workspace" }).click();
  await page().locator("[data-launcher] [data-choice]").first().click();
  const made = async () => Object.keys((await app.state()).tabs).find((t) => !known.includes(t));
  await expect.poll(made).toBeTruthy();
  const tab = (await made())!;
  await expect.poll(() => app.focused()).toBe(tab);
  return tab;
}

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
  { what: "an expired login", error: "Token expired – start claude once", problem: "token expired", closed: /^5h –$/ },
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

test("a new terminal runs PowerShell and takes input", async () => {
  await app.call("settings.set", { startDir: app.work });
  const tab = await newWorkspace();
  await expect(item("work")).toHaveAttribute("data-active");
  await app.expectScreen(tab, "work>");
  await app.type('"sum=$(40+2)"');
  await app.expectScreen(tab, "sum=42");
  await app.type('"color=[$env:NO_COLOR]"');
  await app.expectScreen(tab, "color=[]");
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
  await page().getByRole("textbox", { name: "New name" }).fill("Project");
  await page().keyboard.press("Enter");
  await expect(item("Project")).toBeVisible();
  await item("Project").click({ button: "right" });
  await page().getByRole("menuitem", { name: "Pin" }).click();
  await expect(items().first()).toContainText("Project");
  await expect(item("Project")).toHaveAttribute("data-pinned", "true");
  const count = await items().count();
  await page().getByRole("button", { name: "New workspace" }).click();
  await page().locator("[data-launcher] [data-choice]").first().click();
  await expect(items()).toHaveCount(count + 1);
  await expect(newest()).toHaveAttribute("data-active", "true");
  await expect(items().first()).toContainText("Project");
  // The button shows only while hovered, which a pointer moving on this computer can end.
  await expect(async () => {
    await newest().hover();
    await newest().getByRole("button", { name: "Close" }).click();
  }).toPass();
  await expect(items()).toHaveCount(count);
});

test("plus offers the projects worked in lately", async () => {
  const project = join(app.work, "lately");
  mkdirSync(join(project, ".git"), { recursive: true });
  mkdirSync(join(project, "src"));
  writeFileSync(join(project, ".git", "config"), '[remote "origin"]\n\turl = https://github.com/o/lately.git\n');
  const tab = await newWorkspace();
  await app.expectScreen(tab, ">");
  await app.type(`cd '${join(project, "src")}'`);
  await expect.poll(async () => (await app.call("recent.list")).entries.some((e: any) => e.repo === "o/lately")).toBe(true);
  const count = await items().count();
  const launcher = page().locator("[data-launcher]");
  const plus = page().getByRole("button", { name: "New workspace" });

  await plus.click();
  await expect(launcher.locator("[data-choice]").first()).toBeFocused();
  await page().keyboard.press("Escape");
  await expect(launcher).toHaveCount(0);
  await expect(items()).toHaveCount(count);

  await plus.click();
  const entry = launcher.locator('[data-recent="github"] [data-choice]').filter({ hasText: "o/lately" });
  await expect(entry.locator("[data-github]")).toBeVisible();
  await entry.click();
  await expect(launcher).toHaveCount(0);
  await expect(items()).toHaveCount(count + 1);
  await expect.poll(async () => (await app.state()).tabs[await app.focused()].cwd).toBe(realpathSync.native(project));

  await plus.click();
  await expect(launcher.locator("[data-choice]").first()).toBeFocused();
  await page().keyboard.press("Enter");
  await expect(items()).toHaveCount(count + 2);
});

test("closing the window hides it without a question", async () => {
  const close = page().getByRole("button", { name: "Close window" });
  const visible = () => page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:window|is_visible", { label: "main" }));
  await close.click();
  await expect.poll(visible).toBe(false);
  await expect(dialog()).toHaveCount(0);
  await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:window|show", { label: "main" }));
  await expect.poll(visible).toBe(true);
});

test("quitting asks once with two buttons while a terminal runs, and Cancel keeps everything", async () => {
  await page().evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "quit" }));
  await expect(dialog().getByRole("heading", { name: "Quit shellrunner?" })).toBeVisible();
  await expect(dialog()).toContainText(/\d+ terminals? ends?\./);
  await expect(dialog().getByRole("button", { name: /^(Quit|Cancel)$/ })).toHaveCount(2);
  await page().keyboard.press("Escape");
  await expect(dialog()).toHaveCount(0);
  expect((await app.state()).workspaces.length).toBeGreaterThan(0);
});

test("a computer's workspaces fold away, and plus offers a browser", async () => {
  const own = page().locator("[data-own-computer]");
  const count = await items().count();
  await own.locator("[aria-expanded]").click();
  await expect(items()).toHaveCount(0);
  await own.locator("[aria-expanded]").click();
  await expect(items()).toHaveCount(count);
  await own.getByRole("button", { name: "New workspace" }).click();
  await page().locator("[data-launcher] [data-choice]").filter({ hasText: "Browser" }).click();
  await expect(items()).toHaveCount(count + 1);
  await expect.poll(async () => (await app.state()).tabs[await app.focused()]?.kind).toBe("browser");
  await expect(async () => {
    await newest().hover();
    await newest().getByRole("button", { name: "Close" }).click();
  }).toPass();
  await expect(items()).toHaveCount(count);
});

test("a workspace not worked in for a day steps back @extended", async () => {
  const count = await items().count();
  await newWorkspace();
  // A state the host sends meanwhile puts the real time back.
  await expect(async () => {
    await page().evaluate(() => {
      (window as any).__shellrunnerTest.state().workspaces[0].used = Date.now() / 1000 - 3 * 86400;
    });
    await items().last().click({ button: "right" });
    await page().keyboard.press("Escape");
    await expect(items().first()).toHaveAttribute("data-stale", "true");
  }).toPass();
  await expect(items().last()).not.toHaveAttribute("data-stale", "true");
  await expect(items().first().locator("[data-working]")).toHaveCount(0);
  await expect(async () => {
    await page().evaluate(() => {
      const { workspaces, tabs } = (window as any).__shellrunnerTest.state();
      const own = JSON.stringify(workspaces[0].root);
      Object.keys(tabs).filter((t) => own.includes(`"${t}"`)).forEach((t) => (tabs[t].busy = true));
    });
    await items().last().click({ button: "right" });
    await page().keyboard.press("Escape");
    await expect(items().first().locator("[data-working]")).toHaveCount(1);
  }).toPass();
  await expect(async () => {
    await newest().hover();
    await newest().getByRole("button", { name: "Close" }).click();
  }).toPass();
  await expect(items()).toHaveCount(count);
});

test("another agent asking to close a terminal needs the user's answer", async () => {
  const tab = await app.focused();
  await expect(page().locator("[data-close-asked]")).toHaveCount(0);
  await expect(async () => {
    await page().evaluate((t) => {
      (window as any).__shellrunnerTest.state().tabs[t].closeAsked = Date.now() / 1000;
    }, tab);
    await items().last().click({ button: "right" });
    await page().keyboard.press("Escape");
    await expect(page().locator("[data-close-asked]")).toContainText("Another agent asks to close this one");
    await expect(page().locator("[data-close-asked]").getByRole("button", { name: "Close" })).toBeVisible();
    await expect(page().locator("[data-close-asked]").getByRole("button", { name: "Keep" })).toBeVisible();
  }).toPass();
});

test("another agent asking to put a terminal to sleep needs the user's answer", async () => {
  const tab = await app.focused();
  await expect(page().locator("[data-sleep-asked]")).toHaveCount(0);
  await expect(async () => {
    await page().evaluate((t) => {
      (window as any).__shellrunnerTest.state().tabs[t].sleepAsked = Date.now() / 1000;
    }, tab);
    await items().last().click({ button: "right" });
    await page().keyboard.press("Escape");
    await expect(page().locator("[data-sleep-asked]")).toContainText("Another agent asks to put this one to sleep");
    await expect(page().locator("[data-sleep-asked]").getByRole("button", { name: "Sleep" })).toBeVisible();
    await expect(page().locator("[data-sleep-asked]").getByRole("button", { name: "Keep awake" })).toBeVisible();
  }).toPass();
});

test("another agent asking to move a terminal to another account needs the user's answer", async () => {
  const tab = await app.focused();
  await expect(page().locator("[data-switch-asked]")).toHaveCount(0);
  await expect(async () => {
    await page().evaluate((t) => {
      (window as any).__shellrunnerTest.state().tabs[t].switchAsked = "Claude 2";
    }, tab);
    await items().last().click({ button: "right" });
    await page().keyboard.press("Escape");
    await expect(page().locator("[data-switch-asked]")).toContainText("Another agent asks to move this one to Claude 2");
    await expect(page().locator("[data-switch-asked]").getByRole("button", { name: "Move" })).toBeVisible();
    await expect(page().locator("[data-switch-asked]").getByRole("button", { name: "Stay" })).toBeVisible();
  }).toPass();
});

test("a workspace names the GitHub repository it is in", async () => {
  const repo = join(app.root, "repo");
  mkdirSync(join(repo, ".git"), { recursive: true });
  writeFileSync(join(repo, ".git", "config"), '[remote "origin"]\n\turl = https://github.com/someone/thing.git\n');
  const before = await items().count();
  const made = await app.call<{ workspace: string }>("workspace.create", { cwd: repo, name: "cloned" });
  await item("cloned").hover();
  await expect(page().locator(".layer-tooltip")).toContainText("someone/thing");
  await app.call("workspace.close", { workspace: made.workspace });
  await expect(items()).toHaveCount(before);
  await item("Project").click();
});

test("workspaces are put in another order by dragging, pinned ones stay on top @extended", async () => {
  const count = await items().count();
  const made: string[] = [];
  for (const name of ["one", "two"]) made.push((await app.call<{ workspace: string }>("workspace.create", { cwd: app.work, name })).workspace);
  const names = async () => (await app.state()).workspaces.map((w: any) => w.name as string);
  const drag = async (from: string, onto: string) => {
    const a = (await item(from).boundingBox())!;
    const b = (await item(onto).boundingBox())!;
    await page().mouse.move(a.x + 40, a.y + a.height / 2);
    await page().mouse.down();
    await page().mouse.move(b.x + 40, b.y + 4, { steps: 8 });
    await page().mouse.up();
  };
  await expect(items().last()).toContainText("two");
  const before = await names();
  await item("one").click();
  await drag("two", "one");
  await expect.poll(async () => (await names()).slice(-2)).toEqual(["two", "one"]);
  await expect(items().last()).toContainText("one");
  await expect(item("one")).toHaveAttribute("data-active");
  await drag("two", "Project");
  await expect.poll(names).toEqual([before[0], "two", ...before.slice(1, -2), "one"]);
  for (const workspace of made) await app.call("workspace.close", { workspace });
  await expect(items()).toHaveCount(count);
  await item("Project").click();
});

test("closing a workspace with a working agent asks first", async () => {
  const tab = await newWorkspace();
  const count = await items().count();
  await app.expectScreen(tab, ">");
  await app.type('$Host.UI.RawUI.WindowTitle = "$([char]0x2802) review"; Start-Sleep 600');
  await expect(tabs().locator('[data-provider="claude"]')).toBeVisible();
  await newest().hover();
  await newest().hover();
  await newest().getByRole("button", { name: "Close" }).click();
  await expect(dialog()).toContainText("An agent is still working there");
  await dialog().getByRole("button", { name: "Cancel" }).click();
  await expect(items()).toHaveCount(count);
  await newest().hover();
  await newest().hover();
  await newest().getByRole("button", { name: "Close" }).click();
  await dialog().getByRole("button", { name: "Close", exact: true }).last().click();
  await expect(items()).toHaveCount(count - 1);
});

test("panes split, resize their terminals and keep detached ones running", async () => {
  await item("Project").click();
  const first = await app.focused();
  await app.type('"cols=$($Host.UI.RawUI.WindowSize.Width)"');
  const before = await app.number(first, /cols=(\d+)/);
  await visible().getByRole("button", { name: "Split right" }).click();
  await expect(visible().locator("[data-pane]")).toHaveCount(2);
  await expect.poll(() => app.focused()).not.toBe(first);
  const second = await app.focused();
  await app.expectScreen(second, ">");
  await app.type('"second=$(1+1)"');
  await app.expectScreen(second, "second=2");
  await page().locator(`.term[data-tab="${first}"]`).click();
  await app.type('"now=$($Host.UI.RawUI.WindowSize.Width)"');
  expect(await app.number(first, /now=(\d+)/)).toBeLessThan(before);

  await visible().locator(`[data-tab-id="${second}"]`).click({ button: "right" });
  await page().getByRole("menuitem", { name: "Detach, keeps running" }).click();
  await expect(visible().locator("[data-pane]")).toHaveCount(1);
  await expect(page().locator("[data-detached]")).toHaveCount(1);
  await page().locator("[data-detached]").hover();
  await expect(page().locator(".layer-tooltip")).toContainText("No repository");
  await page().locator("[data-detached]").click();
  await expect(tabs()).toHaveCount(2);
  await app.expectScreen(second, "second=2");
});

test("a browser tab sits next to the terminal and takes links", async () => {
  await visible().getByRole("button", { name: "Open browser" }).click();
  const bar = visible().getByRole("textbox", { name: "Address" });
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

test("a link with its own text shows its target and opens like a written one", async () => {
  const tab = await newWorkspace();
  await app.expectScreen(tab, ">");
  const target = `${app.url}/page/named`;
  await app.type(`Clear-Host; Write-Host "$([char]27)]8;;${target}$([char]7)read-more$([char]27)]8;;$([char]7)"`);
  const find = () =>
    page().evaluate((t) => {
      const view = (window as any).__shellrunnerTest.view(t);
      const row = view.lines.indexOf("read-more");
      return row < 0 ? null : { row, cols: view.cols, rows: view.rows };
    }, tab);
  await expect.poll(find).not.toBeNull();
  const { row, cols, rows } = (await find())!;
  const pane = page().locator(`.term[data-tab="${tab}"]`);
  const box = (await pane.locator(".xterm-screen").boundingBox())!;
  let dialogs = 0;
  page().on("dialog", (d) => (dialogs++, void d.dismiss()));
  const x = box.x + (box.width / cols) * 4;
  const y = box.y + (box.height / rows) * (row + 0.5);
  await page().mouse.move(x, y);
  await expect(pane.locator(".link-target")).toHaveText(target);
  await page().mouse.click(x, y);
  await expect.poll(async () => Object.values((await app.state()).tabs).some((t: any) => t.url === target)).toBe(true);
  expect(dialogs).toBe(0);
  const { id } = (await app.state()).workspaces.find((w: any) => JSON.stringify(w.root).includes(`"${tab}"`));
  await app.call("workspace.close", { workspace: id, force: true });
});

test("a terminal that rings in another workspace gets a dot", async () => {
  await item("Project").click();
  await tabs().first().click();
  const tab = (await tabs().first().getAttribute("data-tab-id"))!;
  // A state sent before the host heard of the click shows the former tab again for a moment.
  await expect.poll(async () => JSON.stringify((await app.call("state")).workspaces)).toContain(`"active":"${tab}"`);
  await expect.poll(() => app.focused()).toBe(tab);
  const stop = join(app.root, "stop-ringing");
  rmSync(stop, { force: true });
  await app.type(`while (-not (Test-Path '${stop}')) { [Console]::Write([char]7); Start-Sleep -Milliseconds 300 }`);
  await newWorkspace();
  await expect(item("Project").locator("[data-waiting]")).toBeVisible();
  await item("Project").click();
  await page().locator(`.term[data-tab="${tab}"]`).click();
  await expect(item("Project").locator("[data-waiting]")).toHaveCount(0);
  writeFileSync(stop, "");
});

for (const [agent, exe, name] of [
  ["codex", "codex", "Codex"],
  ["antigravity", "agy", "Antigravity"],
]) {
  test(`${name} shows that it works, asks and is done like Claude`, async () => {
    // A program of that name that writes what the agent writes; each line it gets is a state.
    const program = join(app.root, `${exe}.exe`);
    const script = join(app.root, `${exe}.mjs`);
    copyFileSync(process.execPath, program);
    writeFileSync(
      script,
      `const say = (state) => process.stdout.write("\\x1b]7501;state=" + state + ":app=${agent}\\x1b\\\\");
say("idle");
console.log(process.env.AGY_CLI_OSC7501 + " ${exe} is ready");
process.stdin.on("data", (line) => say(String(line).trim()));
`,
    );
    const tab = await newWorkspace();
    const title = `Draw the icon with ${name}`;
    const { id } = (await app.state()).workspaces.find((w: any) => JSON.stringify(w.root).includes(`"${tab}"`));
    await app.call("workspace.rename", { workspace: id, name: title });
    await app.expectScreen(tab, ">");
    await app.type(`& '${program}' '${script}'`);
    await app.expectScreen(tab, `on ${exe} is ready`);
    await expect.poll(async () => (await app.state()).tabs[tab].agent, { timeout: 15_000 }).toBe(agent);
    await expect(tabs().locator(`[data-provider="${agent}"]`)).toBeVisible();
    await expect(item(title).locator(`[data-provider="${agent}"]`)).toBeVisible();
    const working = item(title).locator("[data-working]");
    const dot = item(title).locator("[data-waiting]");
    const says = (state: string) => app.call("term.input", { tab, data: `${state}\r`, user: false });
    await says("working");
    await expect(working).toBeVisible({ timeout: 10_000 });
    await item("Project").click();
    await says("blocked:kind=permission");
    await expect(dot).toBeVisible({ timeout: 10_000 });
    await expect.poll(async () => (await app.state()).tabs[tab].status).toBe("asking");
    await item(title).click();
    await expect(dot).toHaveCount(0);
    await page().locator(`.term[data-tab="${tab}"]`).click();
    await expect.poll(() => app.focused()).toBe(tab);
    await says("working");
    await expect.poll(async () => (await app.state()).tabs[tab].status, { timeout: 10_000 }).toBe("working");
    await item("Project").click();
    await says("done");
    await expect(dot).toBeVisible({ timeout: 10_000 });
    await expect(working).toHaveCount(0);
    await app.call("workspace.close", { workspace: id });
  });
}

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

test("holding the shortcut closes one tab and not the next ones too", async () => {
  const stays = await newWorkspace();
  const closes = await newWorkspace();
  const before = Object.keys((await app.state()).tabs);
  await page().keyboard.down("Control");
  await page().keyboard.down("Shift");
  for (let i = 0; i < 8; i++) {
    await page().keyboard.down("KeyW");
    await page().waitForTimeout(200);
  }
  for (const key of ["KeyW", "Shift", "Control"]) await page().keyboard.up(key);
  expect(Object.keys((await app.state()).tabs)).toEqual(before.filter((t) => t !== closes));
  await app.call("tab.close", { tab: stays });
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

  const head = page.locator("[data-peer]");
  await expect(head).toHaveAttribute("data-online", "true");
  const before = await page.locator("[data-ws]").count();
  await head.getByRole("button", { name: "New workspace there" }).click();
  await expect(page.locator("[data-ws]")).toHaveCount(before + 1);
  await expect(page.locator("[data-title]")).toContainText("·");
  await page.locator("[data-ws][data-active]").hover();
  await page.locator("[data-ws][data-active]").getByRole("button", { name: "Close" }).click();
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
  await expect(head).not.toHaveAttribute("data-online", "true", { timeout: 10_000 });
  await expect(head).toContainText("offline");
  await expect(head).toHaveAttribute("data-status", /last seen/);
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
  await expect(head).toContainText("Studio");
  await expect(page.locator("[data-own-computer]")).toBeVisible();
  await dialog().locator('[data-member="computer"]').getByRole("button", { name: "Remove" }).click();
  await expect(dialog().locator("[data-member]")).toHaveCount(1);
  await dialog().getByRole("button", { name: "Close" }).click();
  await expect(head).toHaveCount(0);
  await expect(page.locator("[data-own-computer]")).toBeVisible();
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
  await page.locator("[data-peer]", { hasText: "Studio" }).getByRole("button", { name: "Show its screens" }).click();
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
