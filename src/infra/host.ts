import { Channel, invoke } from "@tauri-apps/api/core";

export const PROTOCOL = 3;

export interface Handlers {
  event: (name: string, data: any) => void;
  output: (tab: string, data: Uint8Array) => void;
}

const waiting = new Map<number, { ok: (v: any) => void; fail: (e: string) => void }>();
let next = 0;
let current: Channel<any> | null = null;
let ended = Promise.resolve();

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Waits for a host that was told to stop: until it closes the connection, at most 10 seconds. Says whether it did. */
export async function hostEnded(): Promise<boolean> {
  const [, gone] = await Promise.all([sleep(800), Promise.race([ended.then(() => true), sleep(10_000).then(() => false)])]);
  return gone;
}

export const NO_ANSWER = "The session host does not answer";

export const LOST = "The connection to the session host was lost";

function failWaiting() {
  for (const w of waiting.values()) w.fail(LOST);
  waiting.clear();
}

/** Whether the host still holds the connection. */
export const isConnected = () => current !== null;

/** The same, but gives up after `ms`. */
export function callWithin<T = any>(ms: number, method: string, params: object = {}): Promise<T> {
  return Promise.race([call<T>(method, params), sleep(ms).then(() => Promise.reject(NO_ANSWER))]);
}

/** Sends a request to the session host and waits for its answer. */
export function call<T = any>(method: string, params: object = {}): Promise<T> {
  if (!current) return Promise.reject("Not connected");
  const id = ++next;
  return new Promise<T>((ok, fail) => {
    waiting.set(id, { ok, fail });
    invoke("host_send", { message: { id, method, params } }).catch((e) => {
      waiting.delete(id);
      fail(String(e));
    });
  });
}

/** Connects to the session host, starting it if it is not running. */
export async function connect(handlers: Handlers): Promise<void> {
  current = null;
  failWaiting();
  const frames = new Channel<any>();
  let closed = false;
  let end = () => {};
  ended = new Promise((r) => (end = r));
  const text = new TextDecoder();
  const output = (raw: ArrayBuffer | number[]) => {
    const bytes = new Uint8Array(raw);
    const end = 1 + bytes[0];
    handlers.output(text.decode(bytes.subarray(1, end)), bytes.subarray(end));
  };
  frames.onmessage = (m) => {
    if (m instanceof ArrayBuffer || Array.isArray(m)) return output(m);
    if (m.event === "disconnected") {
      closed = true;
      end();
      if (current !== frames) return;
      current = null;
      failWaiting();
    }
    if (m.event) return handlers.event(m.event, m.data);
    const w = waiting.get(m.id);
    if (!w) return;
    waiting.delete(m.id);
    if (m.error !== undefined) w.fail(m.error);
    else w.ok(m.ok);
  };
  await invoke("host_connect", { frames });
  if (closed) throw LOST;
  current = frames;
}
