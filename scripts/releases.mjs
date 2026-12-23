import { execFileSync } from "node:child_process";

/** What the terminal keeper does is in these files; any other change takes effect without replacing it. */
export const KEEPER = ["keeper/server.rs", "pty.rs", "ipc.rs", "proto.rs", "shells.rs"].map((f) => `src-tauri/src/${f}`);
/** How many releases a window can be behind and still learn what each of them changed. */
const RELEASES = 20;

/** The title of a pull request as a note, or null when a user notices nothing of it. */
export function note(title) {
  const text = /^(?:feat|fix|perf)(?:\([^)]*\))?!?:\s*(.+)$/.exec(title.trim())?.[1];
  return text ? text[0].toUpperCase() + text.slice(1).replace(/\.$/, "") : null;
}

/** One release from its pull requests (`title`, `files`), new features first. `keeper` says whether the terminal keeper is another one. */
export function release(version, pulls, keeper) {
  const isKeeper = (file) => KEEPER.includes(file);
  const isApp = (file) => /^(src|src-tauri\/src)\//.test(file) && !isKeeper(file);
  const sorted = pulls.toSorted((a, b) => b.title.startsWith("feat") - a.title.startsWith("feat"));
  const notes = (part) => [...new Set(sorted.filter((p) => p.files.some(part)).map((p) => note(p.title)))].filter(Boolean);
  return { version, app: notes(isApp), terminals: notes(isKeeper), keeper };
}

/** The last releases up to `tag`, newest first, read from the merge commits between their tags. */
export function releases(tag, cwd) {
  const git = (...args) => execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  const lines = (text) => text.split("\n").filter(Boolean);
  const tags = lines(git("tag", "--merged", tag, "--sort=-v:refname")).filter((t) => /^v\d+\.\d+\.\d+$/.test(t));
  const pty = (at) => /name = "portable-pty"\nversion = "(.+)"/.exec(git("show", `${at}:src-tauri/Cargo.lock`).replaceAll("\r", ""))?.[1];
  return tags.slice(tags.indexOf(tag), -1).slice(0, RELEASES).map((to) => {
    const from = tags[tags.indexOf(to) + 1];
    const merges = git("log", "--first-parent", "--merges", "--format=%H%x1f%b%x1e", `${from}..${to}`).split("\x1e").map((m) => m.trim());
    const pulls = merges.filter(Boolean).map((merge) => {
      const [commit, body] = merge.split("\x1f");
      return { title: body.split("\n")[0], files: lines(git("diff", "--name-only", `${commit}^1`, commit)) };
    });
    const touched = lines(git("diff", "--name-only", from, to, "--", ...KEEPER.map((f) => `:/${f}`))).length > 0;
    return release(to.slice(1), pulls, touched || pty(from) !== pty(to));
  });
}

/** The notes of one release as text. */
export const asText = ({ app, terminals }) => [...new Set([...app, ...terminals])].map((n) => `- ${n}`).join("\n");
