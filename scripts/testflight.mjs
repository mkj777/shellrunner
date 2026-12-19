import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const maxAgeDays = 60;
const notShipped = /^ios\/(UITests\/|Kit\/Tests\/|test\.sh$|invite\.py$)|\.md$/;

export const shipped = (path) => path.startsWith("ios/") && !notShipped.test(path);

// Runs come newest first; only a `testflight` job that succeeded has uploaded, a skipped one has not.
export function lastUpload(runs, jobsOf) {
  for (const run of runs) {
    const job = jobsOf(run.id).find((job) => job.name === "testflight" && job.conclusion === "success");
    if (job) return { sha: run.head_sha, tag: run.head_branch, at: job.completed_at };
  }
}

export function decide({ force, last, changedSince, now = Date.now() }) {
  if (force) return { upload: true, reason: "forced (IOS_TESTFLIGHT is `force`)" };
  if (!last) return { upload: true, reason: "no earlier successful upload found" };
  const days = Math.floor((now - Date.parse(last.at)) / 86_400_000);
  const since = `the last upload (${last.tag}, ${days} days ago)`;
  if (!(days <= maxAgeDays)) return { upload: true, reason: `${since} is older than ${maxAgeDays} days` };
  const files = changedSince(last.sha).filter(shipped);
  if (files.length) return { upload: true, reason: `the app changed since ${since}: ${files.join(", ")}` };
  return { upload: false, reason: `the app is unchanged since ${since}` };
}

function check() {
  const { GITHUB_REPOSITORY: repo, GITHUB_SHA: head = "HEAD", IOS_TESTFLIGHT } = process.env;
  const api = (path) => JSON.parse(execFileSync("gh", ["api", `repos/${repo}/actions/${path}`], { encoding: "utf8", maxBuffer: 64e6 }));
  const force = IOS_TESTFLIGHT === "force";
  return decide({
    force,
    last: force ? undefined : lastUpload(
      api("workflows/release.yml/runs?per_page=100").workflow_runs,
      (id) => api(`runs/${id}/jobs?filter=all&per_page=100`).jobs,
    ),
    changedSince: (sha) =>
      execFileSync("git", ["diff", "--name-only", "--no-renames", "-z", sha, head, "--", "ios"], { encoding: "utf8" })
        .split("\0")
        .filter(Boolean),
  });
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  let result;
  try {
    result = check();
  } catch (error) {
    result = { upload: true, reason: `the check failed: ${error.message}` };
  }
  const line = `TestFlight: ${result.upload ? "upload" : "skipped"}, ${result.reason}`;
  console.log(line);
  const { GITHUB_OUTPUT, GITHUB_STEP_SUMMARY } = process.env;
  if (GITHUB_OUTPUT) appendFileSync(GITHUB_OUTPUT, `upload=${result.upload}\n`);
  if (GITHUB_STEP_SUMMARY) appendFileSync(GITHUB_STEP_SUMMARY, `${line}\n`);
}
