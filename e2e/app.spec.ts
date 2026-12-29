import { copyFileSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { App } from "./app";
import { parts } from "./parts";

const app = new App();
const { page, items, item, visible, tabs, dialog, firstStart, newWorkspace } = parts(app);
/** Where plus puts a workspace once "Project" is pinned. */
const newest = () => items().nth(1);

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  await firstStart();
});

test.afterAll(async () => {
  await app.shutdown();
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
