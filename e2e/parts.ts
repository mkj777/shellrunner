import { expect, type Locator } from "@playwright/test";
import type { App } from "./app";

/** Closes the workspace of a row in the sidebar, which only its menu does. */
export async function closeByMenu(row: Locator) {
  await row.click({ button: "right" });
  await row.page().getByRole("menuitem", { name: "Close", exact: true }).click();
}

/** The parts of the window that several test files use. */
export function parts(app: App) {
  const page = () => app.page;
  const items = () => page().locator("[data-ws-list] [data-ws]");
  const item = (name: string | RegExp) => items().filter({ has: page().locator("[data-ws-name]", { hasText: name }) });
  const visible = () => page().locator("[data-stage][data-visible]");
  const tabs = () => visible().getByRole("tab");
  const dialog = () => page().locator("[data-dialog]");
  const accounts = () => page().locator("[data-account]");
  const settingsTab = (name: string) => dialog().getByRole("tab", { name }).click();

  /** Answers the question of the first start, sets the agents up in the settings and lets new workspaces begin in the work folder. */
  async function firstStart() {
    await expect(dialog()).toContainText("What shellrunner changes", { timeout: 30_000 });
    await dialog().getByRole("button", { name: "Not now" }).click();
    await page().getByRole("button", { name: "Settings" }).click();
    await settingsTab("Accounts & agents");
    await dialog().getByRole("button", { name: "Set up" }).click();
    await dialog().getByRole("button", { name: "Apply changes" }).click();
    await expect.poll(() => app.read(".claude", "settings.json"), { timeout: 30_000 }).toContain("agent hook");
    await dialog().getByRole("button", { name: "Got it" }).click();
    await expect(dialog()).toHaveCount(0);
    await app.call("workspace.create");
    await app.call("settings.set", { startDir: app.work });
  }

  /** Opens a workspace and returns its terminal once it has the focus. */
  async function newWorkspace(): Promise<string> {
    const { tabs, peers } = await app.state();
    const known = Object.keys(tabs);
    await page().getByRole("button", { name: "New workspace" }).click();
    if (peers.length) await dialog().locator('[data-device="self"]').click();
    await page().locator("[data-launcher] [data-choice]").first().click();
    const made = async () => Object.keys((await app.state()).tabs).find((t) => !known.includes(t));
    await expect.poll(made).toBeTruthy();
    const tab = (await made())!;
    await expect.poll(() => app.focused()).toBe(tab);
    return tab;
  }

  return { page, items, item, visible, tabs, dialog, accounts, settingsTab, firstStart, newWorkspace };
}
