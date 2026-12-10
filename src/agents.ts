// Handover between accounts. Claude Code's hook (shellrunner's helper, see agent_cli.rs) reports when an
// agent's account reached its usage limit or the agent asked to hand over; shellrunner picks the
// account that takes over and Rust continues the session in the same pane (agents.rs).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Account, UsageState } from "./usage";

interface AgentEvent {
  type: "limit" | "handover" | "takeover" | "message" | "delivered";
  pane?: string;
  /** CLAUDE_CONFIG_DIR of the agent as it sees it (Linux path in WSL); null = default account */
  account?: string | null;
  /** WSL distro if the agent runs in WSL */
  distro?: string | null;
  /** handover: the account the agent asked for by name, may be empty */
  target?: string;
  ok?: boolean;
  error?: string | null;
  /** message: sender's pane id ("codex" for Codex jobs), its account and the text */
  from?: string;
  fromAccount?: string;
  /** Workspace of the sender, if shellrunner knows it */
  fromName?: string | null;
  text?: string;
  /** message: the receiver is Claude or Codex, and Claude's status (working, idle, limit) */
  kind?: "claude" | "codex";
  status?: string;
  /** message: when the receiver's status last changed (unix seconds) */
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
  /** Since when the receiver has this status (ms) */
  since: number;
}

export interface HandoverDeps {
  /** Visible accounts: hidden ones never take over */
  accounts: () => Account[];
  usage: (id: string) => UsageState | undefined;
  /** Whether the account may take over automatically at another account's limit */
  autoAllowed: (acc: Account) => boolean;
  notify: (title: string, body: string) => void;
  /** All accounts, hidden ones too: to know which account an agent runs on */
  allAccounts: () => Account[];
  /** After the resume line was typed: answers Claude Code's questions until the session runs */
  afterTakeover: (pane: string) => Promise<void>;
  /** The user has unsent text in the pane's input: /exit would send it along */
  hasDraft: (pane: string) => boolean;
  /** A message for an agent: shown in its pane until Claude reads it */
  onMessage: (m: IncomingMessage) => void;
  /** Claude in that pane read its messages */
  onDelivered: (pane: string) => void;
}

/** Accounts that hit their limit, until when they are skipped */
const exhausted = new Map<string, number>();

const isClaude = (a: Account) => a.kind !== "codex";
/** Windows paths in any spelling: C:\x, C:/x (Git Bash), trailing slash, any case */
const normPath = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
const samePath = (a: string, b: string) => normPath(a) === normPath(b);

/** The name shellrunner's helper shows agents for a folder (bus.rs account_name): .claude2 → Claude 2, .codex-art → Codex art */
function defaultName(id: string): string {
  if (id.startsWith(".codex")) {
    const rest = id.slice(6).replace(/^[-_]+/, "");
    return rest ? `Codex ${rest}` : "Codex";
  }
  const rest = id.replace(/^\.claude/, "").replace(/^[-_]+/, "");
  return rest ? `Claude ${rest}` : "Claude 1";
}

/** Panes with a takeover in progress: further events for them wait until it is done */
const takingOver = new Set<string>();

/** A takeover runs in that pane: nothing else may type there */
export const isTakingOver = (pane: string) => takingOver.has(pane);

/** Bus state of a pane (agents.rs agents_pane) */
export interface PaneState {
  kind?: string | null;
  status: string;
}
export const paneState = (pane: string) => invoke<PaneState | null>("agents_pane", { pane });

/** The Claude account behind the CLAUDE_CONFIG_DIR an agent reported */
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

/** Sessions are shared within a home only: an account in another one cannot resume them */
const sameHome = (a: Account, from: Account | undefined) => !from || (a.home ?? "windows") === (from.home ?? "windows");

/**
 * Account with the most room in its 5-hour window, without the one that just ran out. Claude
 * accounts come first; Codex only if the user let it take over. Only accounts in the same home
 * as the agent's.
 */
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

/** An account named by an agent: display name or folder name, any case */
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
      // The pane stays taken over until Claude Code's questions are answered: nothing else may
      // type into its dialogs
      if (ev.ok) await deps.afterTakeover(ev.pane).catch(() => {});
      takingOver.delete(ev.pane);
      if (!ev.ok) deps.notify("Handover failed", ev.error ?? "");
      return;
    }
    if ((ev.type !== "limit" && ev.type !== "handover") || !ev.pane) return;
    const list = deps.accounts();
    const from = accountFor(deps.allAccounts(), ev);
    if (ev.type === "limit" && from) exhausted.set(from.id, full(deps.usage(from.id)) ?? Date.now() + 30 * 60_000);
    // A handover the agent asked for and the limit it then ran into lead to one takeover only
    if (takingOver.has(ev.pane)) return;
    // Asked for by name: any visible account, Codex too. Otherwise one that may take over by itself.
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
    // /exit is typed into Claude's input: wait until the user sent or cleared what is in it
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
        // Only the Windows default account runs without CLAUDE_CONFIG_DIR in Windows shells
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
