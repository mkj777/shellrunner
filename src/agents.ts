import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Account, UsageState } from "./usage";

interface AgentEvent {
  type: "limit" | "handover" | "takeover" | "message" | "delivered";
  pane?: string;
  account?: string | null;
  distro?: string | null;
  target?: string;
  ok?: boolean;
  error?: string | null;
  from?: string;
  fromAccount?: string;
  fromName?: string | null;
  text?: string;
  kind?: "claude" | "codex";
  status?: string;
  at?: number;
}

export interface IncomingMessage {
  pane: string;
  from: string;
  fromName: string | null;
  fromAccount: string;
  text: string;
  kind: "claude" | "codex";
  status: string;
  since: number;
}

export interface HandoverDeps {
  accounts: () => Account[];
  usage: (id: string) => UsageState | undefined;
  autoAllowed: (acc: Account) => boolean;
  notify: (title: string, body: string) => void;
  allAccounts: () => Account[];
  afterTakeover: (pane: string) => Promise<void>;
  hasDraft: (pane: string) => boolean;
  onMessage: (m: IncomingMessage) => void;
  onDelivered: (pane: string) => void;
}

const exhausted = new Map<string, number>();

const isClaude = (a: Account) => a.kind !== "codex";
const normPath = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
const samePath = (a: string, b: string) => normPath(a) === normPath(b);

function defaultName(id: string): string {
  if (id.startsWith(".codex")) {
    const rest = id.slice(6).replace(/^[-_]+/, "");
    return rest ? `Codex ${rest}` : "Codex";
  }
  const rest = id.replace(/^\.claude/, "").replace(/^[-_]+/, "");
  return rest ? `Claude ${rest}` : "Claude 1";
}

const takingOver = new Set<string>();

export const isTakingOver = (pane: string) => takingOver.has(pane);

export interface PaneState {
  kind?: string | null;
  status: string;
}
export const paneState = (pane: string) => invoke<PaneState | null>("agents_pane", { pane });

export function accountFor(list: Account[], ev: Pick<AgentEvent, "account" | "distro">): Account | undefined {
  const claude = list.filter(isClaude);
  if (ev.distro) return claude.find((a) => (ev.account ? a.linuxConfigDir === ev.account : a.home === "wsl" && a.isDefault));
  return claude.find((a) => (ev.account ? samePath(a.configDir, ev.account) : a.isDefault && a.home !== "wsl"));
}

function full(u: UsageState | undefined): number | null {
  const w = [u?.data?.fiveHour, u?.data?.sevenDay].find((w) => (w?.utilization ?? 0) >= 100);
  if (!w) return null;
  const reset = w.resetsAt ? Date.parse(w.resetsAt) : NaN;
  return reset > Date.now() ? reset : Date.now() + 30 * 60_000;
}

const sameHome = (a: Account, from: Account | undefined) => !from || (a.home ?? "windows") === (from.home ?? "windows");

/** The allowed account with the most room, in the same home as the current one. */
export function pickAccount(
  list: Account[],
  usage: (id: string) => UsageState | undefined,
  from: Account | undefined,
  allowed: (a: Account) => boolean,
): Account | undefined {
  const now = Date.now();
  return list
    .filter((a) => a.id !== from?.id && allowed(a) && sameHome(a, from))
    .filter((a) => (exhausted.get(a.id) ?? 0) < now && full(usage(a.id)) === null)
    .sort(
      (a, b) =>
        Number(isClaude(b)) - Number(isClaude(a)) ||
        (usage(a.id)?.data?.fiveHour?.utilization ?? 50) - (usage(b.id)?.data?.fiveHour?.utilization ?? 50),
    )[0];
}

function byName(list: Account[], name: string): Account | undefined {
  const n = name.trim().toLowerCase();
  return list.find(
    (a) => a.name.toLowerCase() === n || a.id.toLowerCase() === n || a.id.toLowerCase() === `.${n}` || defaultName(a.id).toLowerCase() === n,
  );
}

export async function startAgents(wslHome: { distro: string; uncHome: string; home: string } | null, deps: HandoverDeps) {
  await listen<AgentEvent>("agent-event", async ({ payload: ev }) => {
    if (ev.type === "message" && ev.pane)
      return deps.onMessage({
        pane: ev.pane,
        from: ev.from ?? "",
        fromName: ev.fromName ?? null,
        fromAccount: ev.fromAccount ?? "",
        text: ev.text ?? "",
        kind: ev.kind ?? "claude",
        status: ev.status ?? "",
        since: (ev.at ?? 0) * 1000,
      });
    if (ev.type === "delivered" && ev.pane) return deps.onDelivered(ev.pane);
    if (ev.type === "takeover") {
      if (!ev.pane) return;
      if (ev.ok) await deps.afterTakeover(ev.pane).catch(() => {});
      takingOver.delete(ev.pane);
      if (!ev.ok) deps.notify("Handover failed", ev.error ?? "");
      return;
    }
    if ((ev.type !== "limit" && ev.type !== "handover") || !ev.pane) return;
    const list = deps.accounts();
    const from = accountFor(deps.allAccounts(), ev);
    if (ev.type === "limit" && from) exhausted.set(from.id, full(deps.usage(from.id)) ?? Date.now() + 30 * 60_000);
    if (takingOver.has(ev.pane)) return;
    const named = ev.type === "handover" && ev.target ? byName(list, ev.target) : undefined;
    if (ev.type === "handover" && ev.target && !named) {
      deps.notify("Handover failed", `There is no account "${ev.target}".`);
      return;
    }
    if (named && (named.id === from?.id || !sameHome(named, from))) {
      deps.notify(
        "Handover failed",
        named.id === from?.id ? `The agent already runs on ${named.name}.` : `${named.name} cannot resume this session: it keeps its sessions elsewhere (Windows or WSL).`,
      );
      return;
    }
    const to = named ?? pickAccount(list, deps.usage, from, deps.autoAllowed);
    if (!to) {
      if (ev.type === "limit")
        deps.notify("No account left", `${from?.name ?? "Claude"} reached its limit and no other account that may take over has room.`);
      else deps.notify("Handover failed", "No other account has room.");
      return;
    }
    const pane = ev.pane;
    takingOver.add(pane);
    if (deps.hasDraft(pane)) {
      deps.notify("Handover waits for your input", "Send or clear (Ctrl+C) what you typed in that pane, then the handover starts.");
      const until = Date.now() + 30 * 60_000;
      while (deps.hasDraft(pane) && Date.now() < until) await new Promise((r) => setTimeout(r, 1000));
      if (deps.hasDraft(pane)) {
        takingOver.delete(pane);
        deps.notify("Handover cancelled", "The input in that pane was not sent or cleared within 30 minutes.");
        return;
      }
    }
    invoke("agents_takeover", {
      pane,
      target: {
        kind: to.kind ?? "claude",
        name: to.name,
        configDir: to.configDir,
        linuxConfigDir: to.linuxConfigDir,
        isDefault: to.isDefault && to.home !== "wsl",
        reason: ev.type,
      },
    }).catch((e) => {
      takingOver.delete(pane);
      deps.notify("Handover failed", String(e));
    });
    deps.notify(
      `Continues on ${to.name}`,
      `${from?.name ?? "Claude"} ${ev.type === "limit" ? "reached its limit" : "handed over"}; ${to.kind === "codex" ? "Codex picks up the task" : `the session resumes on ${to.name}`}.`,
    );
  });
  await invoke("agents_start", { wsl: wslHome }).catch(() => {});
}
