import type { Companion } from "../domain/chat";
import { begins, lastSaid, VOICE_COMMAND, type Voice } from "../domain/voice";
import { call } from "../infra/host";
import { begin, chatIn, chats, companions, freeAccount, mainCompanion, nextStart } from "./chat";
import { app, showError } from "./store";

const stateOf = (c?: Companion) => (c?.tab && app.host?.tabs[c.tab]?.voice) || null;

export const voiceIn = (c?: Companion): Voice | null => stateOf(c)?.does ?? null;

/** What was said last in the running conversation, or how it runs until something was. */
export function lastLine(c: Companion): string {
  const how = voiceOf(c);
  const state = stateOf(c);
  if (state && begins(state.does)) return how ? `${how.command} on ${how.account}` : "";
  return lastSaid(chatIn(c.tab)?.items ?? [], state?.since ?? 0) || (state?.does === "muted" ? "Your microphone is off" : "Speak anytime while browsing");
}

/** The chat other than the main companion's that is being talked to. */
export const talking = () => companions().find((c) => !c.main && voiceIn(c));

/** The account a chat runs on or starts with. A program started by hand may run on another than its workspace. */
function accountOf(c: Companion) {
  const all = app.host?.accounts ?? [];
  const tab = c.tab ? app.host?.tabs[c.tab] : undefined;
  const id = tab ? tab.account : (chats.starts[c.id]?.account ?? freeAccount());
  const named = all.find((a) => a.id === id);
  return tab?.agent && named?.kind !== tab.agent ? all.find((a) => a.kind === tab.agent) : named;
}

/** How a chat talks: its account and the command of its program; none where it cannot. */
export function voiceOf(c: Companion): { account: string; command: string } | null {
  const account = accountOf(c);
  const command = account && VOICE_COMMAND[account.kind];
  return command && !app.host?.voiceless?.includes(account.id) ? { account: account.name, command } : null;
}

/** Starts, mutes or ends the voice conversation of a chat. A chat without a session gets one to talk to. */
export async function talk(c: Companion, act: "start" | "mute" | "unmute" | "stop") {
  try {
    const tab = c.tab ?? (act === "start" ? (await begin(nextStart(c))).tab : null);
    if (tab) await call("chat.voice", { tab, act });
  } catch (e) {
    showError(String(e));
  }
}

export const toggleTalk = (c: Companion) => talk(c, voiceIn(c) ? "stop" : "start");

export function toggleMainTalk() {
  const main = mainCompanion();
  if (main && (voiceIn(main) || voiceOf(main))) void toggleTalk(main);
}
