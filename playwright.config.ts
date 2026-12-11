import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  workers: 1,
  timeout: 60_000,
  reporter: "list",
  webServer: { command: "pnpm dev", url: "http://localhost:1430", reuseExistingServer: false },
});
