import type { SetupEntry } from "./types";

export const CATEGORIES = ["Instructions", "Subagents", "Commands", "Skills", "Output styles", "Codex skills", "MCP servers", "Plugins", "Marketplaces", "Codex MCP servers", "Codex plugins", "Codex marketplaces"] as const;
export type Category = (typeof CATEGORIES)[number];

const FOLDERS: Record<string, Category> = { agents: "Subagents", commands: "Commands", skills: "Skills", "output-styles": "Output styles" };
const SETTINGS: Record<string, Category> = {
  mcp: "MCP servers",
  plugin: "Plugins",
  market: "Marketplaces",
  "codex-mcp": "Codex MCP servers",
  "codex-plugin": "Codex plugins",
  "codex-market": "Codex marketplaces",
};

/** What the user sees as one thing: a file, a settings entry or a whole skill. */
export type Unit = { id: string; name: string; category: Category; status: Status; entries: SetupEntry[] };

export type Status = SetupEntry["status"];

function place(key: string): { id: string; name: string; category: Category } {
  const [area, ...rest] = key.split("/");
  if (area in SETTINGS) return { id: key, name: rest.join("/"), category: SETTINGS[area] };
  if (rest.length === 1) return { id: key, name: rest[0], category: "Instructions" };
  const [folder, name] = rest;
  const category = area === "codex" ? "Codex skills" : FOLDERS[folder];
  if (folder === "skills") return { id: `${area}/skills/${name}`, name, category };
  return { id: key, name: rest.slice(1).join("/"), category };
}

const WEIGHT: Status[] = ["conflict", "removed", "newer", "new", "here", "blocked", "same"];

/** The entries grouped into units, each with the status that matters most. */
export function units(entries: SetupEntry[]): Unit[] {
  const found = new Map<string, Unit>();
  for (const entry of entries) {
    const { id, name, category } = place(entry.key);
    const unit = found.get(id) ?? { id, name, category, status: "same" as Status, entries: [] };
    unit.entries.push(entry);
    if (WEIGHT.indexOf(entry.status) < WEIGHT.indexOf(unit.status)) unit.status = entry.status;
    found.set(id, unit);
  }
  return [...found.values()].sort((a, b) => CATEGORIES.indexOf(a.category) - CATEGORIES.indexOf(b.category) || a.name.localeCompare(b.name));
}

/** Whether taking the other computer's version of this entry changes something. */
export const takeable = (e: SetupEntry) => e.status !== "same" && e.status !== "blocked" && (e.theirs !== null || e.status === "removed");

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
