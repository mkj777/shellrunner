import { defineConfig } from "@playwright/test";

if (!process.env.CI && process.env.SHELLRUNNER_E2E !== "1") {
  throw new Error("The e2e tests open shellrunner windows, so they run in CI. Set SHELLRUNNER_E2E=1 to run them here anyway.");
}

export default defineConfig({
  testDir: "e2e",
  workers: 1,
  timeout: 45_000,
  globalTimeout: process.env.CI ? 8 * 60_000 : 0,
  expect: { timeout: 10_000 },
  use: { actionTimeout: 10_000 },
  reporter: "list",
  webServer: { command: "pnpm dev", url: "http://localhost:1430", reuseExistingServer: false },
});
