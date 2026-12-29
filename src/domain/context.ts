import type { Context, Spent } from "./types";

/** From how many tokens on a context is large, and from how many it is too large. */
const LARGE = 120_000;
const TOO_LARGE = 200_000;

export type ContextLook = "calm" | "large" | "too-large";

export const contextLook = ({ tokens }: Context): ContextLook => (tokens >= TOO_LARGE ? "too-large" : tokens >= LARGE ? "large" : "calm");

/** `145k`, rounded down so that a number never names a step it has not reached. */
export const shortTokens = (tokens: number) => (tokens >= 1_000_000 ? `${Math.floor(tokens / 100_000) / 10}M` : `${Math.floor(tokens / 1000)}k`);

const percent = (used: number) => (used < 1 ? "<1%" : `${Math.round(used)}%`);

/** What a workspace used of the limits of one account, such as `Used about 12% of 5h, 3% of 7d`; empty if nothing is known. */
export function spentName({ fiveHour, sevenDay }: Spent): string {
  const parts = [fiveHour ? `${percent(fiveHour)} of 5h` : "", sevenDay ? `${percent(sevenDay)} of 7d` : ""].filter(Boolean);
  return parts.length ? `Used about ${parts.join(", ")}` : "";
}
