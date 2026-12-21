import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const archive = "docs/decisions.md";
const folder = "docs/decisions/";
const mark = /^(- |# )\[superseded \d{4}-\d{2}-\d{2}\] /;
const plain = (line) => line.replace(mark, "$1");
const lines = (text) => text.split(/\r?\n/).filter((line) => line.trim() !== "");
const entries = (text) => {
  const all = lines(text);
  const first = all.findIndex((line) => line.startsWith("- "));
  return first < 0 ? [] : all.slice(first);
};

// Compares the archive from its first entry on; the introduction above it is free. A line may only gain the mark after "- ".
export function archiveChanges(base, merged) {
  const added = entries(merged);
  const take = (matches) => {
    const at = added.findIndex(matches);
    if (at >= 0) added.splice(at, 1);
    return at >= 0;
  };
  const unmatched = entries(base).filter((line) => !take((other) => other === line));
  const lost = unmatched.filter((line) => mark.test(line) || !take((other) => mark.test(other) && plain(other) === line));
  return { lost, added };
}

// `base` and `merged` map the file names in docs/decisions/ to their text.
export function folderProblems(base, merged) {
  const problems = [];
  for (const [name, text] of Object.entries(base)) {
    if (!Object.hasOwn(merged, name)) {
      problems.push(`${name} is missing`);
      continue;
    }
    const [before, after] = [lines(text), lines(merged[name])];
    const marked = !mark.test(before[0]) && mark.test(after[0]);
    if (marked) after[0] = plain(after[0]);
    if (before.join("\n") !== after.join("\n")) problems.push(`${name} was reworded`);
  }
  for (const [name, text] of Object.entries(merged)) {
    if (Object.hasOwn(base, name)) continue;
    if (!/^\d+-[a-z0-9]+(-[a-z0-9]+)*\.md$/.test(name)) problems.push(`${name} is not named <issue number>-<short-name>.md`);
    if (!/^# \d{4}-\d{2}-\d{2} \S/.test(plain(lines(text)[0] ?? ""))) problems.push(`${name} does not start with "# YYYY-MM-DD <title>"`);
  }
  return problems;
}

function check(baseRef) {
  const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64e6 });
  const baseFiles = git("ls-tree", "-r", "-z", "--name-only", baseRef, folder).split("\0").filter(Boolean);
  const base = Object.fromEntries(baseFiles.map((path) => [path.slice(folder.length), git("show", `${baseRef}:${path}`)]));
  const names = existsSync(folder) ? readdirSync(folder, { withFileTypes: true, recursive: true }).filter((entry) => entry.isFile()) : [];
  const merged = Object.fromEntries(
    names.map((entry) => {
      const path = `${entry.parentPath}/${entry.name}`.replaceAll("\\", "/").replace(/\/+/g, "/");
      return [path.slice(folder.length), readFileSync(path, "utf8")];
    }),
  );
  const { lost, added } = archiveChanges(git("show", `${baseRef}:${archive}`), existsSync(archive) ? readFileSync(archive, "utf8") : "");
  return [
    ...lost.map((line) => `${archive} lost: ${line}`),
    ...added.map((line) => `${archive} is an archive and takes no new line: ${line}`),
    ...folderProblems(base, merged).map((problem) => folder + problem),
  ];
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const problems = check(process.argv[2] ?? "origin/main");
  if (problems.length === 0) {
    console.log("Every decision of the base branch is kept.");
  } else {
    console.log(`::error::${problems.length} problem(s) with the decisions. A decision is never deleted or reworded, only marked: [superseded YYYY-MM-DD] after "- " in ${archive}, after "# " in a file of ${folder}, where every new decision gets its own file.`);
    for (const problem of problems) console.log(problem);
    process.exit(1);
  }
}
