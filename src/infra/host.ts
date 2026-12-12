import { Channel, invoke } from "@tauri-apps/api/core";

export const PROTOCOL = 3;

export interface Handlers {
  event: (name: string, data: any) => void;
  output: (tab: string, data: Uint8Array) => void;
}

const waiting = new Map<number, { ok: (v: any) => void; fail: (e: string) => void }>();
let next = 0;

/** Sends a request to the session host and waits for its answer. */
export function call<T = any>(method: string, params: object = {}): Promise<T> {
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
  for (const w of waiting.values()) w.fail("The connection to the session host was lost");
  waiting.clear();
  const frames = new Channel<any>();
  const text = new TextDecoder();
  const output = (raw: ArrayBuffer | number[]) => {
    const bytes = new Uint8Array(raw);
    const end = 1 + bytes[0];
    handlers.output(text.decode(bytes.subarray(1, end)), bytes.subarray(end));
  };
  frames.onmessage = (m) => {
    if (m instanceof ArrayBuffer || Array.isArray(m)) return output(m);
    if (m.event) return handlers.event(m.event, m.data);
    const w = waiting.get(m.id);
    if (!w) return;
    waiting.delete(m.id);
    if (m.error !== undefined) w.fail(m.error);
    else w.ok(m.ok);
  };
  await invoke("host_connect", { frames });
}
