import { Channel, invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { flushSync } from "react-dom";
import { readPicture, upright, type Screen, type Trouble } from "../../domain/screens";

export const feed = {
  name: "the other computer",
  epoch: 0,
  screens: [] as Screen[],
  trouble: { kind: "connecting" } as Trouble | null,
  /** The only screen that is looked at, or all. */
  only: null as number | null,
};

/** Where each screen is drawn. */
export const canvases = new Map<number, HTMLCanvasElement>();
/** Screens whose last picture nobody sees; the next one is not asked for until somebody does. */
const unseen = new Map<number, number>();

const listeners = new Set<() => void>();
let version = 0;

export function change(to: Partial<typeof feed>) {
  Object.assign(feed, to);
  version++;
  flushSync(() => listeners.forEach((l) => l()));
  lookAgain();
}

export function useFeed() {
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => version,
  );
  return feed;
}

/** Asks for the next picture of a screen, unless nobody sees it now. */
function shown(screen: number, epoch: number) {
  unseen.delete(screen);
  if (epoch !== feed.epoch) return;
  if (document.hidden || (feed.only ?? screen) !== screen) return void unseen.set(screen, epoch);
  invoke("screens_next", { screen, epoch }).catch(() => {});
}

/** Goes over a copy, as a screen that still nobody sees is noted again. */
const lookAgain = () => [...unseen].forEach(([screen, epoch]) => shown(screen, epoch));

document.addEventListener("visibilitychange", lookAgain);
setInterval(lookAgain, 1000);

async function draw(raw: ArrayBuffer | number[]) {
  const { screen, epoch, parts } = readPicture(raw);
  const pictures = await Promise.all(parts.map((p) => createImageBitmap(new Blob([p.jpeg], { type: "image/jpeg" })).catch(() => null)));
  const canvas = canvases.get(screen);
  const about = feed.screens[screen];
  if (epoch === feed.epoch && canvas && about) {
    if (canvas.width !== about.width || canvas.height !== about.height) Object.assign(canvas, { width: about.width, height: about.height });
    const context = canvas.getContext("2d", { alpha: false });
    context?.setTransform(...upright(about));
    pictures.forEach((p, i) => p && context?.drawImage(p, parts[i].x, parts[i].y));
  }
  pictures.forEach((p) => p?.close());
  shown(screen, epoch);
}

function heard(message: any) {
  if (message.event === "screens") {
    const { epoch, list } = message.data;
    unseen.clear();
    change({ epoch, screens: list, trouble: null, only: feed.only !== null && feed.only < list.length ? feed.only : null });
  } else if (message.event === "trouble") {
    change({ trouble: message.data });
  } else if (message.event === "disconnected") {
    change({ trouble: { kind: "lost" } });
    setTimeout(connect, 2000);
  } else if (message.ok?.name) {
    change({ name: message.ok.name });
  } else if (message.error) {
    const other = String(message.error).startsWith("Unknown method");
    change({ trouble: { kind: other ? "here" : "failed", text: message.error } });
  }
}

let current: Channel<any> | null = null;

export async function connect() {
  const frames = new Channel<any>();
  current = frames;
  unseen.clear();
  frames.onmessage = (m) => {
    if (current !== frames) return;
    if (m instanceof ArrayBuffer || Array.isArray(m)) draw(m);
    else heard(m);
  };
  change({ epoch: 0, trouble: { kind: "connecting" } });
  await invoke("screens_connect", { frames }).catch((e) => change({ trouble: { kind: "failed", text: String(e) } }));
}
