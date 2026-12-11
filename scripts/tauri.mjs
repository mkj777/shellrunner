import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { join } from "node:path";

const cli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");
const args = process.argv.slice(2);
const env = { ...process.env };
if (args[0] === "dev" && process.platform === "win32" && !env.WEBVIEW2_USER_DATA_FOLDER) {
  env.WEBVIEW2_USER_DATA_FOLDER = join(env.LOCALAPPDATA ?? "", "shellrunner-dev", "webview");
}
const run = spawnSync(process.execPath, [cli, ...args], { stdio: "inherit", env });
process.exit(run.status ?? 1);
