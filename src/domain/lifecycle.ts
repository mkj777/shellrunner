export interface HostInfo {
  agents: string[];
  terminals: number;
  working: number;
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** What would end, or null when nothing would be lost: idle and sleeping agents are resumed. */
export function endingText(info: HostInfo): string | null {
  const parts: string[] = [];
  if (info.terminals) parts.push(`${plural(info.terminals, "terminal")} ${info.terminals === 1 ? "ends" : "end"}`);
  if (info.working) parts.push(`${plural(info.working, "agent")} ${info.working === 1 ? "is" : "are"} working`);
  return parts.length ? `${parts.join(", ")}.` : null;
}

export function quitQuestion(info: HostInfo): string | null {
  const ending = endingText(info);
  return ending && `${ending} Agents that were open are resumed next time.`;
}

/** What "Restart everything" ends and which agents are resumed. */
export function restartEverythingText(info: HostInfo): string {
  const ending = info.terminals || info.working ? endingText(info) : "No terminal ends.";
  const resumed = info.agents.length ? ` Agents that were open are resumed: ${info.agents.join(", ")}.` : "";
  return `${ending}${resumed}`;
}

/** The terminal keeper of the new version works with the running one only if the release says so with the same protocol. */
export function keeperCompatible(running: unknown, announced: unknown): boolean {
  return typeof running === "number" && typeof announced === "number" && running === announced;
}
