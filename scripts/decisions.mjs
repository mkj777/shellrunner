import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const superseded = /^- \[superseded \d{4}-\d{2}-\d{2}\] /;
const plain = (line) => line.replace(superseded, "- ");
const lines = (text) => text.split(/\r?\n/).filter((line) => line.trim() !== "");

// Lines of the base file that the merge result no longer has; a line may only gain `[superseded YYYY-MM-DD]` after "- ".
export function lostLines(base, merged) {
  const have = new Map();
  for (const line of lines(merged)) have.set(line, (have.get(line) ?? 0) + 1);
  const retired = new Map();
  for (const line of lines(merged)) {
    if (superseded.test(line)) retired.set(plain(line), [...(retired.get(plain(line)) ?? []), line]);
  }
  const take = (line) => {
    const left = have.get(line) ?? 0;
    if (left > 0) have.set(line, left - 1);
    return left > 0;
  };
  const lost = [];
  for (const line of lines(base)) {
    if (take(line)) continue;
    const marked = superseded.test(line) ? undefined : (retired.get(line) ?? []).find((candidate) => have.get(candidate) > 0);
    if (marked === undefined || !take(marked)) lost.push(line);
  }
  return lost;
}

export function decisionsWarning(changed) {
  const code = changed.some((file) => file.startsWith("src/") || file.startsWith("src-tauri/"));
  return code && !changed.includes("docs/decisions.md");
}

function check(baseRef) {
  const output = { encoding: "utf8", maxBuffer: 64e6 };
  const base = execFileSync("git", ["show", `${baseRef}:docs/decisions.md`], output);
  const merged = readFileSync("docs/decisions.md", "utf8");
  const changed = execFileSync("git", ["diff", "--name-only", "--no-renames", baseRef, "HEAD"], output).split("\n").filter(Boolean);
  if (decisionsWarning(changed)) {
    console.log("::warning file=docs/decisions.md::Decision recorded? src or src-tauri changed, docs/decisions.md did not.");
  }
  if (base === merged) return [];
  return lostLines(base, merged);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const lost = check(process.argv[2] ?? "origin/main");
  if (lost.length === 0) {
    console.log("docs/decisions.md keeps every line of the base branch.");
  } else {
    console.log(`::error file=docs/decisions.md::${lost.length} line(s) of the base branch are missing in the merge result. Put them back; to retire one, put [superseded YYYY-MM-DD] after "- ".`);
    for (const line of lost) console.log(`missing: ${line}`);
    process.exit(1);
  }
}
