import { docked, sameFolder, type Chat, type Companion, type Sent } from "../domain/chat";
import type { ModelGuide, ModelInfo } from "../domain/models";
import type { Recent } from "../domain/types";
import { withTopic } from "../domain/work";
import { call } from "../infra/host";
import { focus, reveal } from "./commands";
import { app, changed, changedSoon, showError } from "./store";

export type Section = "chat" | "tasks" | "pulls" | "issues";

const KEY = "shellrunner.chat.v1";

interface Saved {
  /** The folders of the projects in the dock. */
  dock: string[] | null;
  /** The companion whose chat is shown. */
  shown: string;
  /** The folder of the project in the column; it stays while a chat without a project is shown. */
  project: string;
  /** What is written and not sent, by companion. */
  drafts: Record<string, string>;
  /** What the next message of a companion's chat is about. */
  topics: Record<string, string>;
}

function load(): Saved {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return { dock: saved?.dock ?? null, shown: saved?.shown ?? "", project: saved?.project ?? "", drafts: saved?.drafts ?? {}, topics: saved?.topics ?? {} };
  } catch {
    return { dock: null, shown: "", project: "", drafts: {}, topics: {} };
  }
}

/** A conversation the host keeps sending. */
interface Followed {
  tab: string;
  chat: Chat | null;
  /** What its model is writing right now. */
  live: string[];
}

const nothing = (): Followed => ({ tab: "", chat: null, live: [] });

export const chats = {
  ...load(),
  section: "chat" as Section,
  /** The conversation on the stage, and the one of the main companion beside it. */
  followed: { shown: nothing(), beside: nothing() },
  /** What of the main companion is open. */
  sheet: "" as "" | "chat" | "tasks",
  /** What the next session of a chat without one starts with, where that was chosen. */
  starts: {} as Record<string, Pick<Start, "account" | "model" | "effort">>,
  /** The last messages sent from here, until the conversation has them. */
  sent: {} as Record<string, Sent[]>,
  quickStart: false,
  /** The companion whose name and figure are being changed. */
  identity: "",
  /** What a chat can run with, once it was asked for. */
  models: [] as ModelInfo[],
  /** Something about the shown chat that its user should know. */
  note: null as { tab: string; text: string } | null,
};

const keep = () => localStorage.setItem(KEY, JSON.stringify({ dock: chats.dock, shown: chats.shown, project: chats.project, drafts: chats.drafts, topics: chats.topics }));

export const companions = (): Companion[] => app.host?.companions ?? [];
export const mainCompanion = () => companions().find((c) => c.main);
/** Whether the user still has to choose their main companion. */
export const needsMain = () => !!app.host?.companions && !mainCompanion();
export const companion = (id: string) => companions().find((c) => c.id === id);
/** The chat that is shown; the one used last where nothing was chosen or it is gone. */
export const shownChat = (): Companion | undefined => companion(chats.shown) ?? [...companions()].filter((c) => !c.main).sort((a, b) => b.used - a.used)[0];

/** The projects in the dock. The first time these are the ones used last. */
export function dock(): string[] {
  if (chats.dock) return chats.dock;
  const latest = [...companions()].filter((c) => c.project && !c.main).sort((a, b) => a.used - b.used);
  return latest.reduce<string[]>((open, c) => docked(open, c.project!), []);
}

export function openMain(sheet: typeof chats.sheet) {
  chats.sheet = sheet;
  changed();
}

export function showChat(c: Companion) {
  if (c.main) return openMain("chat");
  chats.sheet = "";
  chats.shown = c.id;
  chats.section = "chat";
  chats.quickStart = false;
  if (c.project) {
    chats.dock = docked(dock(), c.project);
    chats.project = c.project;
  }
  keep();
  changed();
}

/** Shows the project that stands `d` places further in the dock, or at place `at`. */
export function showProject({ d = 0, at }: { d?: number; at?: number }) {
  const open = dock();
  const now = open.findIndex((p) => sameFolder(p, chats.project || shownChat()?.project || ""));
  const path = open[at ?? (now + d + open.length) % open.length];
  const chat = path && latestIn(path);
  if (chat) showChat(chat);
}

const latestIn = (path: string) => companions().filter((c) => !c.main && !!c.project && sameFolder(c.project, path)).sort((a, b) => b.used - a.used)[0];

export function showSection(section: Section) {
  chats.section = section;
  changed();
}

export function quickStart(open: boolean) {
  chats.quickStart = open;
  changed();
}

export function editIdentity(id: string) {
  chats.identity = id;
  changed();
}

/** Shows the terminal of a chat. The chat and its draft stay as they are. */
export const openTerminal = (c: Companion) => c.tab && showTerminal(c.tab);

export function showTerminal(tab: string) {
  app.terminals = true;
  chats.sheet = "";
  watchChat(null);
  reveal({ tab });
}

export function backToChats() {
  app.terminals = false;
  focus.shown = "";
  changed();
}

export async function loadModels() {
  if (chats.models.length) return;
  try {
    chats.models = (await call<ModelGuide>("models.get")).models.filter((m) => m.cli);
    changed();
  } catch {
    /* The menus then only show what runs. */
  }
}

export interface Places {
  entries: Recent[];
  /** Repositories in the start folder. */
  nearby: Recent[];
}

export const places = () => call<Places>("recent.list").catch((): Places => ({ entries: [], nearby: [] }));

export interface Start {
  /** For the main companion, which is in no project. */
  main?: boolean;
  folder?: string;
  account?: string;
  model?: string;
  effort?: string;
  text?: string;
}

/** Starts a chat and shows it once its companion is there. */
export async function startChat(start: Start) {
  quickStart(false);
  await begin(start).catch((e) => showError(String(e)));
}

/** What a chat whose session ended, or that has none yet, begins its next one with. */
export const nextStart = (c: Companion): Start => ({ account: freeAccount(), ...chats.starts[c.id], ...(c.main ? { main: true } : { folder: c.project ?? undefined }) });

export async function begin(start: Start): Promise<{ tab: string }> {
  const begun = await call<{ tab: string; companion: string | null }>("chat.start", start);
  const id = begun.companion;
  if (!id || start.main) return begun;
  chats.shown = id;
  chats.section = "chat";
  if (start.folder) {
    chats.dock = docked(dock(), start.folder);
    chats.project = start.folder;
  }
  keep();
  changed();
  return begun;
}

/** Opens a project: its latest chat, or a new one if it has none. */
export function openProject(folder: string, start: Omit<Start, "folder" | "text"> = {}) {
  const chat = latestIn(folder);
  if (chat) showChat(chat);
  else startChat({ ...start, folder });
}

export function leaveDock(path: string) {
  chats.dock = dock().filter((p) => p !== path);
  keep();
  changed();
}

/** The account a chat gets where none was chosen: not the one that is kept for the user. */
export function freeAccount(): string | undefined {
  const { accounts, settings } = app.host!;
  const all = accounts.filter((a) => !a.hidden && ["claude", "codex", "antigravity"].includes(a.kind));
  return (all.find((a) => a.id !== settings.mainAccount) ?? all[0])?.id;
}

/** Changes what a chat runs with; without a session it counts for the next one. */
export function setChat(c: Companion, what: { account?: string; model?: string; effort?: string; mode?: string }) {
  if (c.tab) return void call("chat.set", { tab: c.tab, ...what }).catch((e) => showError(String(e)));
  chats.starts[c.id] = { ...chats.starts[c.id], ...what };
  changed();
}

/** Something about a chat: shown in it while it is open, otherwise over the page. */
export function onNote(note: { tab: string; text: string }) {
  const c = companions().find((c) => c.tab === note.tab);
  const open = chats.sheet ? chats.sheet === "chat" && !!c?.main : chats.section === "chat" && !!c && c === shownChat();
  if (c && !open) return showError(`${c.name}: ${note.text}`);
  chats.note = note;
  changed();
}

export function dropNote() {
  chats.note = null;
  changed();
}

export function setDraft(id: string, text: string) {
  if (text) chats.drafts[id] = text;
  else delete chats.drafts[id];
  keep();
  changed();
}

/** Sets what the next message in a chat is about, and goes there. */
export function talkAbout(c: Companion, topic: string) {
  chats.topics[c.id] = topic;
  showChat(c);
}

export function dropTopic(id: string) {
  delete chats.topics[id];
  keep();
  changed();
}

/** The conversation of a terminal as the host last sent it, if it is followed. */
export const chatIn = (tab?: string | null) => (tab ? (followersOf(tab)[0]?.chat ?? null) : null);
export const liveIn = (tab?: string | null) => (tab ? (followersOf(tab)[0]?.live ?? []) : []);

const followersOf = (tab: string) => Object.values(chats.followed).filter((f) => f.tab === tab);

/** Follows the conversation of a terminal, on the stage or beside it. Reading it wakes no sleeping agent. */
export async function watchChat(tab: string | null, beside = false) {
  const place = beside ? "beside" : "shown";
  if (chats.followed[place].tab === (tab ?? "")) return;
  const now = (chats.followed[place] = { ...nothing(), tab: tab ?? "" });
  changed();
  if (!tab) return void call("chat.leave", { beside }).catch(() => {});
  try {
    onChat(await call<Chat>("chat.get", { tab, quiet: true, live: true, beside }));
  } catch {
    now.tab = "";
  }
}

/** The conversations have to be asked for again after a new connection to the host. */
export function forgetWatched() {
  for (const f of Object.values(chats.followed)) f.tab = "";
}

export function onChat(chat: Chat) {
  for (const f of followersOf(chat.tab)) f.chat = chat;
  changedSoon();
}

export function onLive({ tab, texts }: { tab: string; texts: string[] }) {
  for (const f of followersOf(tab)) f.live = texts;
  changedSoon();
}

/** A message the agent could not take goes back to where it was written. */
export function onUnsent({ tab, text, ended }: { tab: string; text: string; ended?: boolean }) {
  const c = companions().find((c) => c.tab === tab);
  if (!c) return;
  chats.sent[tab] = [];
  if (ended && !c.project && !c.main) return showError(`The chat with ${c.name} ended before it took this message: ${text}`);
  setDraft(c.id, [text, chats.drafts[c.id]].filter(Boolean).join("\n\n"));
  showError(`${c.name} could not take your message. It is back in the chat.`);
}

const SHOWN_AS_SENT = 20_000;

function forgetSent(tab: string, text: string) {
  chats.sent[tab] = (chats.sent[tab] ?? []).filter((m) => m.text !== text);
  changed();
}

/** Sends what is written; it stays there if that fails. A chat whose session ended gets a new one. */
export async function sendDraft(c: Companion) {
  const draft = (chats.drafts[c.id] ?? "").trim();
  if (!draft) return;
  const topic = chats.topics[c.id];
  const text = topic ? withTopic(topic, draft) : draft;
  setDraft(c.id, "");
  if (topic) dropTopic(c.id);
  try {
    if (!c.tab) return void (await begin({ ...nextStart(c), text }));
    await call("chat.send", { tab: c.tab, text });
    chats.sent[c.tab] = [...(chats.sent[c.tab] ?? []), { text, at: Date.now() }].slice(-5);
    setTimeout(() => forgetSent(c.tab!, text), SHOWN_AS_SENT);
    changed();
  } catch (e) {
    if (topic) chats.topics[c.id] = topic;
    setDraft(c.id, [draft, chats.drafts[c.id]].filter(Boolean).join("\n\n"));
    showError(String(e));
  }
}

export async function sendText(c: Companion, text: string) {
  if (c.tab) await call("chat.send", { tab: c.tab, text }).catch((e) => showError(String(e)));
}

/** Gives a chat a new, empty session under the same name. */
export const startAgain = (c: Companion) => call("chat.fresh", { id: c.id }).catch((e) => showError(String(e)));

export const stopAgent = (c: Companion) => c.tab && call("term.input", { tab: c.tab, data: "\x1b" }).catch((e) => showError(String(e)));

/** Picks a numbered choice the agent shows. */
export const answerQuestion = (c: Companion, key: string) => c.tab && call("term.input", { tab: c.tab, data: key }).catch((e) => showError(String(e)));

export const decideCall = (id: string, yes: boolean) => call("calls.decide", { id, yes }).catch((e) => showError(String(e)));
