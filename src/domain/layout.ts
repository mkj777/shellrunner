import type { Account, AgentKind, Context, Node, Pane, State, Tab, Workspace } from "./types";

/** Terminals of a workspace with the same agent and account; `agent` is null for one that works without an agent. */
export interface AgentGroup {
  agent: AgentKind | null;
  /** The name of the account, where it is known. */
  account: string;
  open: number;
  working: number;
  waiting: number;
}

/** The agents in a workspace, one group for each account they run on. An account of another provider is only what the terminal was opened with, so it is left out. */
export function agentsIn(root: Node, tabs: Record<string, Tab>, accounts: Account[] = []): AgentGroup[] {
  const groups = new Map<string, AgentGroup>();
  for (const tab of panes(root).flatMap((pane) => pane.tabs.map((id) => tabs[id]))) {
    const waits = tab?.waiting || tab?.asks;
    if (!tab || (!tab.agent && !tab.busy && !waits)) continue;
    const own = accounts.find((a) => a.id === tab.account && a.kind === tab.agent);
    const key = `${tab.agent} ${own?.id ?? ""}`;
    const group = groups.get(key) ?? { agent: tab.agent, account: own?.name ?? "", open: 0, working: 0, waiting: 0 };
    group.open++;
    if (tab.busy) group.working++;
    if (waits) group.waiting++;
    groups.set(key, group);
  }
  return [...groups.values()];
}

/** What a row has room for: all groups in their order, or first those that wait for the user and then the working ones where some have to go. */
export function shownAgents(groups: AgentGroup[], room: number): { shown: AgentGroup[]; more: AgentGroup[] } {
  if (groups.length <= room) return { shown: groups, more: [] };
  const weight = (g: AgentGroup) => (g.waiting ? 2 : g.working ? 1 : 0);
  const first = [...groups].sort((a, b) => weight(b) - weight(a));
  return { shown: first.slice(0, room), more: first.slice(room) };
}

/** The largest context among the agents of a workspace; none where no session says it. */
export function contextOf(ws: Workspace, tabs: Record<string, Tab>): Context | null {
  const all = panes(ws.root).flatMap((pane) => pane.tabs.map((id) => tabs[id]?.context ?? null));
  return all.reduce((most, c) => (c && c.tokens > (most?.tokens ?? 0) ? c : most), null);
}

export function panes(node: Node): Pane[] {
  return node.type === "pane" ? [node] : [...panes(node.a), ...panes(node.b)];
}

/** The state as drawn: other computers' workspaces behind the own ones. */
export function withPeerWorkspaces(next: State, shownThere: ReadonlyMap<string, string>): State {
  const there = next.peers.flatMap((p) => p.workspaces.map((w) => ({ ...w, peer: p.id, pinned: false })));
  for (const ws of there)
    for (const pane of panes(ws.root)) {
      const shown = shownThere.get(pane.id);
      if (shown && pane.tabs.includes(shown)) pane.active = shown;
    }
  return { ...next, workspaces: [...next.workspaces, ...there] };
}

export function focusedPane(ws: Workspace, focused: Record<string, string>): Pane {
  const all = panes(ws.root);
  return all.find((p) => p.id === focused[ws.id]) ?? all[0];
}

export function placeOf(state: State | null, tab: string): { ws: Workspace; pane: Pane } | undefined {
  for (const ws of state?.workspaces ?? []) {
    const pane = panes(ws.root).find((p) => p.tabs.includes(tab));
    if (pane) return { ws, pane };
  }
}
