import type { SetupEntry } from "./types";

export const TOOLS = [
  { id: "claude", name: "Claude Code" },
  { id: "codex", name: "Codex" },
] as const;
export type Tool = (typeof TOOLS)[number]["id"];

export const CATEGORIES = ["Instructions", "Subagents", "Commands", "Skills", "Output styles", "MCP servers", "Plugins", "Marketplaces"] as const;
export type Category = (typeof CATEGORIES)[number];

const FOLDERS: Record<string, Category> = { agents: "Subagents", commands: "Commands", skills: "Skills", "output-styles": "Output styles" };
const SETTINGS: Record<string, Category> = { mcp: "MCP servers", plugin: "Plugins", market: "Marketplaces" };

/** What the user sees as one thing: a file, a settings entry or a whole skill. */
export type Unit = { id: string; name: string; tool: Tool; category: Category; status: Status; entries: SetupEntry[] };

export type Status = SetupEntry["status"];

function place(key: string): { id: string; name: string; tool: Tool; category: Category } {
  const [area, ...rest] = key.split("/");
  const tool: Tool = area === "codex" || area.startsWith("codex-") ? "codex" : "claude";
  const setting = SETTINGS[area.replace("codex-", "")];
  if (setting) return { id: key, name: rest.join("/"), tool, category: setting };
  if (rest.length === 1) return { id: key, name: rest[0], tool, category: "Instructions" };
  const [folder, name] = rest;
  const category = FOLDERS[folder];
  if (folder === "skills") return { id: `${area}/skills/${name}`, name, tool, category };
  return { id: key, name: rest.slice(1).join("/"), tool, category };
}

const WEIGHT: Status[] = ["conflict", "removed", "newer", "new", "here", "blocked", "same"];

/** The entries grouped into units, each with the status that matters most. */
export function units(entries: SetupEntry[]): Unit[] {
  const found = new Map<string, Unit>();
  for (const entry of entries) {
    const { id, ...at } = place(entry.key);
    const unit = found.get(id) ?? { id, ...at, status: "same" as Status, entries: [] };
    unit.entries.push(entry);
    if (WEIGHT.indexOf(entry.status) < WEIGHT.indexOf(unit.status)) unit.status = entry.status;
    found.set(id, unit);
  }
  return [...found.values()].sort((a, b) => CATEGORIES.indexOf(a.category) - CATEGORIES.indexOf(b.category) || a.name.localeCompare(b.name));
}

/** What both computers end with: this computer's version, the other's, or nothing. */
export type Outcome = "mine" | "theirs" | "none";

export const OUTCOMES: Outcome[] = ["mine", "theirs", "none"];

/** Whether the outcome can be applied to this entry. */
export const choosable = (e: SetupEntry, outcome: Outcome) => {
  if (outcome === "none") return true;
  if (e.status === "same") return false;
  return outcome === "theirs" ? e.theirs !== null && e.status !== "blocked" : e.mine !== null;
};

export type Act = "added" | "replaced" | "deleted" | null;

/** What an outcome does to the entry on each computer. */
export function actions(e: SetupEntry, outcome: Outcome): { here: Act; there: Act } {
  const target = outcome === "mine" ? e.mine : outcome === "theirs" ? e.theirs : null;
  const on = (have: string | null): Act => (target === null ? (have === null ? null : "deleted") : have === null ? "added" : have === target ? null : "replaced");
  return { here: on(e.mine), there: on(e.theirs) };
}

/** The direction of a change only one computer made; none for a deletion or a change on both sides. */
export function oneSided(e: SetupEntry): Outcome | null {
  if (e.status === "new" || e.status === "newer") return "theirs";
  return e.status === "here" && e.mine !== null ? "mine" : null;
}

export const KIND: Record<Category, string> = {
  Instructions: "Instructions",
  Subagents: "Subagent",
  Commands: "Command",
  Skills: "Skill",
  "Output styles": "Output style",
  "MCP servers": "MCP server",
  Plugins: "Plugin",
  Marketplaces: "Marketplace",
};

/** What the user can do with a unit: decide it, take it over, send it, or nothing. */
export type Group = "decide" | "from" | "to" | "cannot" | "same";

const differing = (unit: Unit) => unit.entries.filter((e) => e.status !== "same");

export function groupOf(unit: Unit): Group {
  const open = differing(unit);
  if (!open.length) return "same";
  const possible = open.filter((e) => e.status !== "blocked");
  if (!possible.length) return "cannot";
  const ways = new Set(possible.map(oneSided));
  if (ways.size === 1 && ways.has("theirs")) return "from";
  if (ways.size === 1 && ways.has("mine")) return "to";
  return "decide";
}

/** Whether a computer has the entry but could not read it, so a missing version proves nothing. */
const unread = (e: SetupEntry) => e.status === "blocked" && (e.reason === "cannot be read" || (e.mine === null && e.theirs === null));

const missing = (unit: Unit, side: "mine" | "theirs") => unit.entries.every((e) => e[side] === null && !unread(e));

const all = (entries: SetupEntry[], check: (e: SetupEntry) => boolean) => entries.length > 0 && entries.every(check);

/** Whether one computer deleted the entry; the other may have changed it since. */
const deleted = (e: SetupEntry, side: "mine" | "theirs") => e[side] === null && ["conflict", side === "mine" ? "here" : "removed"].includes(e.status);

/** A unit's difference in a few words, for its line in the list. */
export function state(unit: Unit, there: string): string {
  const group = groupOf(unit);
  const open = differing(unit).filter((e) => group === "cannot" || e.status !== "blocked");
  if (group === "same") return "Identical";
  if (group === "cannot") return open[0].reason ?? "Cannot sync";
  if (group === "from") return missing(unit, "mine") ? "New" : "Changed";
  if (group === "to") return missing(unit, "theirs") ? "New" : "Changed";
  if (all(open, (e) => deleted(e, "theirs") || oneSided(e) === "theirs")) return missing(unit, "theirs") ? `Deleted on ${there}` : `Some files deleted on ${there}`;
  if (all(open, (e) => deleted(e, "mine") || oneSided(e) === "mine")) return missing(unit, "mine") ? "Deleted here" : "Some files deleted here";
  return all(open, (e) => e.status === "conflict" && e.mine !== null && e.theirs !== null) ? "Different on both" : "Files differ both ways";
}

/** Why the unit is listed, as one line above it. */
export function why(unit: Unit, there: string): string {
  const group = groupOf(unit);
  const short = state(unit, there);
  const open = differing(unit);
  if (group === "same") return "The same on both computers";
  if (group === "from") return short === "New" ? `Only on ${there}` : `Changed on ${there}`;
  if (group === "to") return short === "New" ? "Only on this computer" : "Changed on this computer";
  if (group === "cannot") {
    const where = missing(unit, "mine") ? `Only on ${there}, cannot sync` : missing(unit, "theirs") ? "Only on this computer, cannot sync" : "Cannot sync";
    return `${where}: ${short}`;
  }
  const left = open.some((e) => e.status === "conflict") ? "changed" : "still";
  if (short === `Deleted on ${there}`) return `${short}, ${left} on this computer`;
  if (short === "Deleted here") return `Deleted on this computer, ${left} on ${there}`;
  const newer = open.find((e) => e.status === "conflict")?.newer;
  return newer ? `${short}, ${newer === "here" ? "this computer's" : `${there}'s`} is newer` : short;
}

/** What `why` leaves unsaid about one file of a unit: which computer has it, and its reason. */
export function remark(unit: Unit, e: SetupEntry, there: string): string {
  const shared = unit.entries.some((o) => o.mine !== null) && unit.entries.some((o) => o.theirs !== null);
  const alone = shared && !unread(e) && (e.mine === null) !== (e.theirs === null);
  const owner = alone ? (e.mine === null ? `Only on ${there}` : "Only on this computer") : null;
  const said = unit.entries.length === 1 && e.status === "blocked";
  return [owner, said ? null : e.reason].filter(Boolean).join(" · ");
}

export type Option = { outcome: Outcome; label: string; possible: boolean };

/** The choices that make sense for a unit, named after what they do. */
export function choices(unit: Unit, there: string): Option[] {
  const mine = unit.entries.some((e) => e.mine !== null);
  const theirs = unit.entries.some((e) => e.theirs !== null);
  const list: [Outcome, string][] =
    mine === theirs
      ? [["mine", "Use this computer's"], ["theirs", `Use ${there}'s`], ["none", "Delete on both"]]
      : mine
        ? [["mine", `Copy to ${there}`], ["none", "Delete here"]]
        : [["theirs", "Copy here"], ["none", `Delete on ${there}`]];
  return list.map(([outcome, label]) => ({ outcome, label, possible: unit.entries.some((e) => !unread(e) && choosable(e, outcome)) }));
}

const VERB: Record<Exclude<Act, null>, string> = { added: "adds", replaced: "replaces", deleted: "deletes" };

/** What a chosen outcome will do, as one sentence. */
export function effect(unit: Unit, outcome: Outcome, there: string): string {
  const places = new Map<string, string[]>();
  for (const side of ["here", "there"] as const) {
    for (const e of unit.entries.filter((e) => choosable(e, outcome))) {
      const act = actions(e, outcome)[side];
      if (!act) continue;
      const where = side === "here" ? "here" : `on ${there}`;
      const list = places.get(VERB[act]) ?? [];
      if (!list.includes(where)) places.set(VERB[act], [...list, where]);
    }
  }
  const text = [...places].map(([verb, where]) => `${verb} it ${where.join(" and ")}`).join(" and ");
  return text ? `${text[0].toUpperCase()}${text.slice(1)}.` : "Changes nothing.";
}
