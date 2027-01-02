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

export const chats = {
  ...load(),
  section: "chat" as Section,
  /** The conversation that is shown, as the host last sent it. */
  open: null as Chat | null,
  /** What the model of the shown chat is writing right now. */
  live: [] as string[],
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
export const companion = (id: string) => companions().find((c) => c.id === id);
/** The chat that is shown; the one used last where nothing was chosen or it is gone. */
export const shownChat = (): Companion | undefined => companion(chats.shown) ?? [...companions()].filter((c) => !c.main).sort((a, b) => b.used - a.used)[0];

/** The projects in the dock. The first time these are the ones used last. */
export function dock(): string[] {
  if (chats.dock) return chats.dock;
  const latest = [...companions()].filter((c) => c.project && !c.main).sort((a, b) => a.used - b.used);
  return latest.reduce<string[]>((open, c) => docked(open, c.project!), []);
}

export function showChat(c: Companion) {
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

async function begin(start: Start) {
  const { companion: id } = await call<{ companion: string | null }>("chat.start", start);
  if (!id) return;
  chats.shown = id;
  chats.section = "chat";
  if (start.folder) {
    chats.dock = docked(dock(), start.folder);
    chats.project = start.folder;
  }
  keep();
  changed();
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

export const setChat = (c: Companion, what: { account?: string; model?: string; effort?: string; mode?: string }) => c.tab && call("chat.set", { tab: c.tab, ...what }).catch((e) => showError(String(e)));

export function onNote(note: { tab: string; text: string }) {
  chats.note = note;
  changed();
}

export const dropNote = () => onNote({ tab: "", text: "" });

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

let watched = "";
/** Follows the conversation of a terminal. Reading it wakes no sleeping agent. */
export async function watchChat(tab: string | null) {
  if (watched === (tab ?? "")) return;
  watched = tab ?? "";
  chats.open = null;
  chats.live = [];
  changed();
  if (!tab) return;
  try {
    onChat(await call<Chat>("chat.get", { tab, quiet: true, live: true }));
  } catch {
    if (watched === tab) watched = "";
  }
}

/** The conversation has to be asked for again after a new connection to the host. */
export const forgetWatched = () => (watched = "");

export function onChat(chat: Chat) {
  if (chat.tab !== watched) return;
  chats.open = chat;
  changedSoon();
}

export function onLive({ tab, texts }: { tab: string; texts: string[] }) {
  if (tab !== watched) return;
  chats.live = texts;
  changedSoon();
}

/** A message the agent could not take goes back to where it was written. */
export function onUnsent({ tab, text }: { tab: string; text: string }) {
  const c = companions().find((c) => c.tab === tab);
  if (!c) return;
  chats.sent[tab] = [];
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
    if (!c.tab) return await begin({ folder: c.project ?? undefined, text });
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
