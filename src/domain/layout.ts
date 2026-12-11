import type { Node, Pane, State, Workspace } from "./types";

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
