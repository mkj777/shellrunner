import type { ChatItem } from "./chat";
import { blocks, type Inline } from "./markdown.ts";

/** What the voice conversation of a session does; "live" where its program says something else. */
export type Voice = "waiting" | "connecting" | "listening" | "speaking" | "muted" | "live";

/** The command with which each program starts its own voice conversation. */
export const VOICE_COMMAND: Record<string, string> = { claude: "/voice call", codex: "/voice", antigravity: "/voice live" };

/** Whether nobody can be heard yet. */
export const begins = (voice: Voice) => voice === "waiting" || voice === "connecting";

export function phase(voice: Voice, name: string): string {
  switch (voice) {
    case "waiting":
      return `Starts when ${name} is free`;
    case "connecting":
      return "Connecting…";
    case "listening":
      return "Listening…";
    case "speaking":
      return `${name} is speaking…`;
    case "muted":
      return "Muted";
    case "live":
      return "Live";
  }
}

const LINE = 160;

const plain = (parts: Inline[]) => parts.map((p) => p.text).join("");

/** What was said last in a conversation that began at `since`, in one line without its markup. */
export function lastSaid(items: ChatItem[], since: number): string {
  const last = items.filter((i) => (i.role === "user" || i.role === "agent") && i.text.trim()).at(-1);
  if (!last || (last.at && Date.parse(last.at) < since * 1000)) return "";
  const first = blocks(last.text).find((b) => b.kind === "paragraph");
  const text = first ? first.lines.map(plain).join(" ") : last.text;
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > LINE ? `${line.slice(0, LINE - 1).trimEnd()}…` : line;
}
