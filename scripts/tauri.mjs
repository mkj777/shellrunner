import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const cli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");
const args = process.argv.slice(2);
const env = { ...process.env };
if (args[0] === "dev" && process.platform === "win32" && !env.WEBVIEW2_USER_DATA_FOLDER) {
  env.WEBVIEW2_USER_DATA_FOLDER = join(env.LOCALAPPDATA ?? "", "shellrunner-dev", "webview");
}
if (args[0] === "dev") env.SHELLRUNNER_OWNER = String(process.pid);
if (args[0] === "build" || args[0] === "bundle") {
  const root = join(import.meta.dirname, "..");
  if (/^version = "0\.0\.0"/m.test(readFileSync(join(root, "src-tauri", "Cargo.toml"), "utf8"))) {
    const describe = ["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*"];
    const tag = spawnSync("git", describe, { cwd: root, encoding: "utf8" }).stdout?.trim();
    if (tag) args.splice(1, 0, `--config=${JSON.stringify({ version: tag.slice(1) })}`);
  }
}
const run = spawnSync(process.execPath, [cli, ...args], { stdio: "inherit", env });
process.exit(run.status ?? 1);
