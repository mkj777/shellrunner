import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { asText, releases } from "./releases.mjs";

const [folder, repo, tag] = process.argv.slice(2);
const bundles = [
  { suffix: "_x64-setup.exe", platforms: ["windows-x86_64", "windows-x86_64-nsis"] },
  { suffix: "_universal.app.tar.gz", platforms: ["darwin-aarch64", "darwin-x86_64", "darwin-universal", "darwin-aarch64-app", "darwin-x86_64-app", "darwin-universal-app"] },
];

const keeper = readFileSync(fileURLToPath(new URL("../src-tauri/src/keeper.rs", import.meta.url)), "utf8").match(/pub const PROTOCOL: u32 = (\d+);/);
if (!keeper) throw new Error("keeper.rs has no PROTOCOL");

const platforms = {};
for (const bundle of bundles) {
  const found = readdirSync(folder).filter((name) => name.endsWith(`${bundle.suffix}.sig`));
  if (found.length !== 1) throw new Error(`Expected one signature of *${bundle.suffix}, found ${found.length}`);
  const signature = readFileSync(join(folder, found[0]), "utf8").trim();
  const url = `https://github.com/${repo}/releases/download/${tag}/${found[0].slice(0, -".sig".length)}`;
  for (const platform of bundle.platforms) platforms[platform] = { signature, url };
}

const history = releases(tag, import.meta.dirname);
const version = tag.replace(/^v/, "");
if (history[0]?.version !== version) throw new Error(`The history of ${tag} is missing`);
console.log(JSON.stringify({ version, notes: asText(history[0]), keeper_protocol: Number(keeper[1]), releases: history, pub_date: new Date().toISOString(), platforms }, null, 2));
