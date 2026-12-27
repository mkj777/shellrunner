import type { Account, AgentKind, Node, Pane, State, Tab, Workspace } from "./types";

/** Terminals of a workspace with the same agent and account; `agent` is null for one that works without an agent. */
export interface AgentGroup {
  agent: AgentKind | null;
  /** The name of the account, where it is known. */
  account: string;
  open: number;
  working: number;
}

/** The agents in a workspace, one group for each account they run on. An account of another provider is only what the terminal was opened with, so it is left out. */
export function agentsIn(root: Node, tabs: Record<string, Tab>, accounts: Account[] = []): AgentGroup[] {
  const groups = new Map<string, AgentGroup>();
  for (const tab of panes(root).flatMap((pane) => pane.tabs.map((id) => tabs[id]))) {
    if (!tab || (!tab.agent && !tab.busy)) continue;
    const own = accounts.find((a) => a.id === tab.account && a.kind === tab.agent);
    const key = `${tab.agent} ${own?.id ?? ""}`;
    const group = groups.get(key) ?? { agent: tab.agent, account: own?.name ?? "", open: 0, working: 0 };
    group.open++;
    if (tab.busy) group.working++;
    groups.set(key, group);
  }
  return [...groups.values()];
}

/** What a row has room for: all groups in their order, or the working ones first where some have to go. */
export function shownAgents(groups: AgentGroup[], room: number): { shown: AgentGroup[]; more: AgentGroup[] } {
  if (groups.length <= room) return { shown: groups, more: [] };
  const first = [...groups].sort((a, b) => Number(b.working > 0) - Number(a.working > 0));
  return { shown: first.slice(0, room), more: first.slice(room) };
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
