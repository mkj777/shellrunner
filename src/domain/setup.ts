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

/** Which outcomes make sense for a unit: taking the version of a computer that has none is the same as deleting. */
export function outcomesOf(unit: Unit): Outcome[] {
  const has = (side: "mine" | "theirs") => unit.entries.some((e) => e[side] !== null);
  return OUTCOMES.filter((o) => o === "none" || has(o));
}

/** The direction of a change only one computer made; none for a deletion or a change on both sides. */
export function oneSided(e: SetupEntry): Outcome | null {
  if (e.status === "new" || e.status === "newer") return "theirs";
  return e.status === "here" && e.mine !== null ? "mine" : null;
}

/** What one computer has of an entry, for the list. */
export function held(e: SetupEntry, side: "here" | "there"): string {
  const own = side === "here" ? e.mine : e.theirs;
  const other = side === "here" ? e.theirs : e.mine;
  if (own === null) return "Missing";
  if (other === null) return "Has it";
  if (e.status === "same") return "Same";
  if (e.status === "blocked") return "Differs";
  if (e.status === "conflict") return e.newer === side ? "Changed, newer" : "Changed";
  const changed = (e.status === "newer") === (side === "there");
  return changed ? "Changed" : "Unchanged";
}

export function statusText(entry: { status: Status; mine: string | null; theirs: string | null }): string {
  switch (entry.status) {
    case "new":
      return "New there";
    case "newer":
      return "Changed there";
    case "removed":
      return "Deleted there";
    case "conflict":
      return "Differs";
    case "blocked":
      return "Cannot sync";
    case "same":
      return "Same";
    case "here":
      return entry.theirs === null ? "Only here" : entry.mine === null ? "Deleted here" : "Changed here";
  }
}
