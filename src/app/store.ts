import { useSyncExternalStore } from "react";
import type { IconNode } from "lucide";
import type { CloseAnswer, Closing } from "../domain/families";
import type { HostInfo } from "../domain/lifecycle";
import type { SetupStatus, State } from "../domain/types";
import type { Offer } from "../domain/update";
import { loadPlace, loadPreferences, savePlace } from "../infra/preferences";

export type MenuEntry =
  | { text: string; action: () => void; icon?: IconNode | null; hint?: string; enabled?: boolean; danger?: boolean; checked?: boolean }
  | "-";

export interface Menu {
  items: MenuEntry[];
  x: number;
  y: number;
}

export type Dialog =
  | { kind: "confirm"; title: string; text: string; ok: string; cancel: string; answer: (yes: boolean) => void }
  | { kind: "close"; name: string; closing: Closing; answer: (which: CloseAnswer) => void }
  | { kind: "error"; text: string }
  | { kind: "update"; offer: Offer; info: HostInfo | null; answer: (pick: "app" | "everything" | null) => void }
  | { kind: "settings" }
  | { kind: "calls" }
  | { kind: "device" }
  | { kind: "compare"; peer?: string; connected?: string }
  | { kind: "account" }
  | { kind: "setup"; status: SetupStatus; onSkip: () => void }
  | { kind: "welcome" }
  | { kind: "pair"; address: string; code: string; qr: string; connected?: string };

/** How the session host is doing, as seen from here. */
export type Link = "connecting" | "ready" | "silent";

export const app = {
  host: null as State | null,
  link: "connecting" as Link,
  place: loadPlace(),
  preferences: loadPreferences(),
  menu: null as Menu | null,
  dialog: null as Dialog | null,
  renaming: null as { kind: "ws" | "tab"; id: string; value: string } | null,
  maximized: false,
  /** Whether the choice of where a new workspace starts is shown. */
  launcher: false,
  /** Whether the terminals are shown although the chat view is on. */
  terminals: false,
  /** Whether workspaces of another computer went away by themselves and left none, so the choice must not take the keyboard. */
  unasked: false,
  update: { version: null as string | null, current: "", status: null as string | null, installing: false, ready: false, offer: null as Offer | null, hidden: null as string | null },
};

const listeners = new Set<() => void>();
let version = 0;

/** Tells the window that something in `app` is different now. */
export function changed() {
  version++;
  listeners.forEach((l) => l());
}

let queued = false;
/** Like `changed`, but at most once per frame, for what the host sends. */
export function changedSoon() {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    changed();
  });
}

export function useApp() {
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => version,
  );
  return app;
}

export const keepPlace = () => savePlace(app.place);

/** Questions another dialog was opened over; each comes back once that one is closed. */
const covered: Dialog[] = [];
const QUESTIONS: Dialog["kind"][] = ["confirm", "close", "update", "setup"];

export function openDialog(dialog: Dialog) {
  if (app.dialog && QUESTIONS.includes(app.dialog.kind)) covered.push(app.dialog);
  app.dialog = dialog;
  app.menu = null;
  changed();
}

/** Closes a dialog whose question was answered, without its dismissal. */
export function finishDialog() {
  app.dialog = covered.pop() ?? null;
  changed();
}

export function closeDialog() {
  const old = app.dialog;
  app.dialog = covered.pop() ?? null;
  dismiss(old);
  changed();
}

/** Waits until no dialog is open, or only one of the kind `except`. */
export function dialogsClosed(except?: Dialog["kind"]): Promise<void> {
  return new Promise((resolve) => {
    const look = () => {
      if (app.dialog && app.dialog.kind !== except) return;
      listeners.delete(look);
      resolve();
    };
    listeners.add(look);
    look();
  });
}

function dismiss(dialog: Dialog | null) {
  if (dialog?.kind === "confirm") dialog.answer(false);
  if (dialog?.kind === "close" || dialog?.kind === "update") dialog.answer(null);
  if (dialog?.kind === "setup") dialog.onSkip();
}

/** Asks the user to confirm something. */
export function ask(title: string, text: string, ok: string, cancel = "Cancel"): Promise<boolean> {
  return new Promise((resolve) => openDialog({ kind: "confirm", title, text, ok, cancel, answer: resolve }));
}

/** Asks whether to close a workspace alone or together with its subagents. */
export function askClose(name: string, closing: Closing): Promise<CloseAnswer> {
  return new Promise((resolve) => openDialog({ kind: "close", name, closing, answer: resolve }));
}

/** Asks whether to install an update; closing the question picks nothing. */
export function askInstall(offer: Offer, info: HostInfo | null): Promise<"app" | "everything" | null> {
  return new Promise((resolve) => openDialog({ kind: "update", offer, info, answer: resolve }));
}

export const showError = (text: string) => openDialog({ kind: "error", text });

let pointer = { x: 0, y: 0 };
const track = (e: MouseEvent) => (pointer = { x: e.clientX, y: e.clientY });
window.addEventListener("pointerdown", track, true);
window.addEventListener("contextmenu", track, true);

/** Opens a menu at `at`, else where the pointer last was. */
export function openMenu(items: MenuEntry[], at?: { x: number; y: number }) {
  app.menu = { items, ...(at ?? pointer) };
  changed();
}

export function closeMenu() {
  if (!app.menu) return;
  app.menu = null;
  changed();
}
