import { expect } from "@playwright/test";

export default function change(data) {
  const guide = (plan) =>
    data.modelGuide((model, provider) => {
      if (provider === "claude") return ["Example Claude"];
      if (provider === "codex") {
        return model === "gpt-6-3-astra" && plan === "go" ? "Needs ChatGPT Plus" : ["Example Codex"];
      }
      return "No Antigravity account here";
    });
  data.answers["models.get"] = guide("go");
  data.answers["models.refresh"] = null;

  const open = async (page) => {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("tab", { name: "Models", exact: true }).click();
    const row = page.locator('[data-model-row="web-design"]');
    await row.getByRole("button", { name: /Web pages and interfaces/ }).click();
    await expect(row.getByText("Needs ChatGPT Plus", { exact: true })).toBeVisible();
    return row;
  };
  data.shots = {
    "models-go": open,
    "models-plus": async (page) => {
      const row = await open(page);
      const update = (plan) => page.evaluate((view) => window.__answer("models.get", view), guide(plan));
      const codex = row.getByText("Example Codex", { exact: true });

      await update("plus");
      await expect(codex).toBeVisible({ timeout: 7_000 });
      await update("go");
      await expect(row.getByText("Needs ChatGPT Plus", { exact: true })).toBeVisible({ timeout: 7_000 });
      await update("plus");
      await page.getByRole("button", { name: "Refresh models and accounts" }).click();
      await expect(codex).toBeVisible({ timeout: 2_000 });
      expect(await page.evaluate(() => window.__sent.some(({ method }) => method === "models.refresh"))).toBe(true);
    },
  };
}
