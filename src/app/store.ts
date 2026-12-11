import { useSyncExternalStore } from "react";
import type { IconNode } from "lucide";
import type { SetupStatus, State } from "../domain/types";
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
  | { kind: "error"; text: string }
  | { kind: "settings" }
  | { kind: "compare"; peer?: string; connected?: string }
  | { kind: "account" }
  | { kind: "setup"; status: SetupStatus; onSkip: () => void }
  | { kind: "pair"; address: string; code: string; qr: string; connected?: string };

export interface AgentMessage {
  from: string;
  text: string;
  hint: string;
}

export const app = {
  host: null as State | null,
  place: loadPlace(),
  preferences: loadPreferences(),
  menu: null as Menu | null,
  dialog: null as Dialog | null,
  renaming: null as { kind: "ws" | "tab"; id: string; value: string } | null,
  messages: new Map<string, AgentMessage[]>(),
  maximized: false,
  update: { version: null as string | null, current: "", status: null as string | null, installing: false },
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

export function openDialog(dialog: Dialog) {
  const old = app.dialog;
  app.dialog = dialog;
  app.menu = null;
  dismiss(old);
  changed();
}

/** Closes a dialog whose question was answered, without its dismissal. */
export function finishDialog() {
  app.dialog = null;
  changed();
}

export function closeDialog() {
  const old = app.dialog;
  app.dialog = null;
  dismiss(old);
  changed();
}

function dismiss(dialog: Dialog | null) {
  if (dialog?.kind === "confirm") dialog.answer(false);
  if (dialog?.kind === "setup") dialog.onSkip();
}

/** Asks the user to confirm something. */
export function ask(title: string, text: string, ok: string, cancel = "Cancel"): Promise<boolean> {
  return new Promise((resolve) => openDialog({ kind: "confirm", title, text, ok, cancel, answer: resolve }));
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
