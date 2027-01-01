// Decides which jobs of ci.yml a change needs. On a pull request the change is what it does to main, on main
// what came since the last commit whose run was green, so a green run always stands for the whole state.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const CI = ".github/workflows/ci.yml";
const SETUP = ".github/actions/setup/action.yml";

/** The jobs that run only when a change needs them. `check` and the gate always report. */
export const JOBS = ["rust-macos", "rust-windows-build", "rust-windows", "e2e", "shots", "ios-kit", "ios-app"];
/** Parts of the job `check`: the quick checks, and format and clippy. */
const PARTS = ["check", "clippy"];
export const ALL = [...PARTS, ...JOBS];

const TESTS = ["check", "clippy", "rust-macos", "rust-windows"];
const APP = [...TESTS, "e2e", "ios-kit"];
const WINDOW = ["check", "e2e", "shots"];

/** What a path concerns; the first match counts, and a path that matches none concerns everything. */
const RULES = [
  [/^models\/.*\.json$/, [...APP, "shots"]],
  [/^models\//, ["check", "shots"]],
  [/^docs\/models\.md$/, ["check"]],
  [/\.md$|^docs\/|^\.claude\/|^(\.gitignore|app-icon\.svg)$/, []],
  [/^src-tauri\/(tests|\.config)\//, TESTS],
  [/^src-tauri\//, APP],
  [/^(src\/|(index|screens)\.html$|(vite\.config\.ts|tsconfig\.json|package\.json|pnpm-lock\.yaml)$)/, WINDOW],
  [/^(e2e\/|playwright\.config\.ts$)/, ["check", "e2e"]],
  [/^scripts\/plan\.mjs$/, ALL],
  [/^scripts\/check\.sh$/, PARTS],
  [/^scripts\/(shots\/|models\.mjs$)/, ["check", "shots"]],
  [/^scripts\//, ["check"]],
  [/^ios\/(test\.sh|invite\.py)$/, []],
  [/^ios\/Kit\/Tests\//, ["ios-kit"]],
  [/^ios\/Kit\//, ["ios-kit", "ios-app"]],
  [/^ios\//, ["ios-app"]],
  [/^\.github\/(workflows\/|actionlint\.yaml$)/, ["check"]],
];
export const concerns = (path) => RULES.find(([pattern]) => pattern.test(path))?.[1] ?? ALL;

/** Whether a file ends up in the program that the e2e tests and the tests of the phone start. */
export const inApp = (path) => path.startsWith("src-tauri/") || path.startsWith("models/") ? concerns(path).includes("ios-kit") : path === SETUP;

/** A workflow as the text above its jobs and the text of each job. */
export function split(text) {
  const [head, body] = text.replaceAll("\r\n", "\n").split("\njobs:\n");
  const jobs = `\n${body}`.split(/\n(?=  [\w-]+:\n)/).slice(1);
  return { head, jobs: new Map(jobs.map((job) => [job.slice(2, job.indexOf(":")), job.trimEnd()])) };
}

/** What a change of ci.yml itself concerns: the jobs it changes, and everything when it changes more than that. */
export function workflowConcerns(before, after) {
  const [old, now] = [split(before), split(after)];
  const changed = [...new Set([...old.jobs.keys(), ...now.jobs.keys()])].filter((job) => old.jobs.get(job) !== now.jobs.get(job));
  if (old.head !== now.head || changed.some((job) => job !== "check" && !JOBS.includes(job))) return ALL;
  return ["check", ...changed.flatMap((job) => (job === "check" ? PARTS : job === "rust-windows-build" ? ["rust-windows", "e2e"] : [job]))];
}

/** The parts for the changed `files`, each with the first file that needs it. `workflow` is ci.yml before and after. */
export function partsFor(files, workflow) {
  const why = new Map();
  for (const file of files) {
    const parts = file === CI && workflow ? workflowConcerns(...workflow) : concerns(file);
    for (const part of parts) if (!why.has(part)) why.set(part, file);
  }
  return why;
}

/** The outputs of the job `plan`. */
export function plan({ everything, files = [], workflow }) {
  const why = everything ? new Map(ALL.map((part) => [part, everything])) : partsFor(files, workflow);
  for (const job of ["rust-windows", "e2e"]) {
    if (why.has(job) && !why.has("rust-windows-build")) why.set("rust-windows-build", why.get(job));
  }
  return {
    jobs: JOBS.filter((job) => why.has(job)),
    check: why.has("clippy") ? "--fast" : why.has("check") ? "--no-rust" : "--decisions",
    why: Object.fromEntries(ALL.filter((part) => why.has(part)).map((part) => [part, why.get(part)])),
  };
}

/** The newest commit before this one whose whole state is known to be green. Runs come newest first. */
export const lastGreen = (runs, isBefore) =>
  runs.find((run) => run.event !== "pull_request" && run.head_branch === "main" && run.conclusion === "success" && isBefore(run.head_sha))?.head_sha;

/** The jobs that did not do what was planned: a planned one that is not green, or any that failed. */
export const unmet = (planned, results) =>
  Object.entries(results).filter(([job, result]) => result !== "success" && (result !== "skipped" || planned.includes(job))).map(([job, result]) => `${job}: ${result}`);

const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64e6 });

function change() {
  const { EVENT, LABELS = "", GITHUB_REPOSITORY: repo } = process.env;
  if (EVENT === "workflow_dispatch") return { full: true, everything: "started by hand" };
  if (LABELS.split(" ").includes("full-ci")) return { full: true, everything: "label full-ci" };
  let base = "HEAD^1";
  if (EVENT !== "pull_request") {
    const answer = execFileSync("gh", ["api", `repos/${repo}/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=100`], { encoding: "utf8", maxBuffer: 64e6 });
    const before = new Set(git("rev-list", "HEAD").split("\n"));
    base = lastGreen(JSON.parse(answer).workflow_runs, (sha) => before.has(sha));
    if (!base) return { everything: "no green run of main found" };
  }
  const files = git("diff", "--name-only", "--no-renames", "-z", base, "HEAD").split("\0").filter(Boolean);
  const workflow = files.includes(CI) ? [base, "HEAD"].map((at) => git("show", `${at}:${CI}`)) : undefined;
  return { files, workflow, since: git("rev-parse", "--short", base).trim() };
}

function main() {
  let what;
  try {
    what = change();
  } catch (error) {
    what = { everything: `the changes are unknown: ${error.message.split("\n")[0]}` };
  }
  const { jobs, check, why } = plan(what);
  const ci = split(git("show", `HEAD:${CI}`)).jobs;
  const app = [...git("ls-tree", "-r", "-z", "HEAD").split("\0").filter((line) => inApp(line.split("\t")[1] ?? "")), ci.get("rust-windows-build"), ci.get("ios-kit")];
  const outputs = {
    jobs: JSON.stringify(jobs),
    check,
    full: Boolean(what.full),
    app: createHash("sha256").update(app.join("\n")).digest("hex").slice(0, 16),
  };
  const lines = [
    what.everything ? `Everything runs: ${what.everything}.` : `${what.files.length} files changed since ${what.since}.`,
    "",
    "| Part | Runs because of |",
    "| --- | --- |",
    ...ALL.map((part) => `| ${part} | ${why[part] ?? "– not needed"} |`),
  ];
  console.log([...lines, "", ...Object.entries(outputs).map(([name, value]) => `${name}=${value}`)].join("\n"));
  const { GITHUB_OUTPUT, GITHUB_STEP_SUMMARY } = process.env;
  if (GITHUB_OUTPUT) appendFileSync(GITHUB_OUTPUT, Object.entries(outputs).map(([name, value]) => `${name}=${value}\n`).join(""));
  if (GITHUB_STEP_SUMMARY) appendFileSync(GITHUB_STEP_SUMMARY, `${lines.join("\n")}\n`);
}

function gate() {
  const needs = JSON.parse(process.env.NEEDS);
  const results = Object.fromEntries(Object.entries(needs).map(([job, { result }]) => [job, result]));
  console.log(Object.entries(results).map(([job, result]) => `${job}: ${result}`).join("\n"));
  const wrong = unmet(["plan", ...JSON.parse(needs.plan.outputs.jobs ?? "[]")], results);
  for (const line of wrong) console.log(`::error::${line}`);
  process.exitCode = wrong.length ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) (process.argv[2] === "--gate" ? gate : main)();
