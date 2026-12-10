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

/** The side that wins: the other computer's, this one's, or neither. */
export type Side = "theirs" | "mine";

/** Whether this side can be made the state of both computers. */
export const choosable = (e: SetupEntry, side: Side) =>
  e.status !== "same" && (side === "theirs" ? e.status !== "blocked" : e.mine !== null || (e.theirs !== null && e.status !== "blocked"));

/** What choosing a side does to the entry. */
export function effect(e: SetupEntry, side: Side): "copy here" | "copy there" | "delete here" | "delete there" {
  if (side === "theirs") return e.theirs === null ? "delete here" : "copy here";
  return e.mine === null ? "delete there" : "copy there";
}

/** Preselected: only what is new or changed over there and nowhere else. */
export const suggested = (e: SetupEntry) => e.status === "new" || e.status === "newer";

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
