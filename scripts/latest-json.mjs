import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [folder, repo, tag] = process.argv.slice(2);
const bundles = [
  { suffix: "_x64-setup.exe", platforms: ["windows-x86_64", "windows-x86_64-nsis"] },
  { suffix: "_universal.app.tar.gz", platforms: ["darwin-aarch64", "darwin-x86_64", "darwin-universal", "darwin-aarch64-app", "darwin-x86_64-app", "darwin-universal-app"] },
];

const platforms = {};
for (const bundle of bundles) {
  const found = readdirSync(folder).filter((name) => name.endsWith(`${bundle.suffix}.sig`));
  if (found.length !== 1) throw new Error(`Expected one signature of *${bundle.suffix}, found ${found.length}`);
  const signature = readFileSync(join(folder, found[0]), "utf8").trim();
  const url = `https://github.com/${repo}/releases/download/${tag}/${found[0].slice(0, -".sig".length)}`;
  for (const platform of bundle.platforms) platforms[platform] = { signature, url };
}

console.log(JSON.stringify({ version: tag.replace(/^v/, ""), notes: "", pub_date: new Date().toISOString(), platforms }, null, 2));
