export interface HostInfo {
  agents: string[];
  terminals: number;
  working: number;
  /** The terminals do not answer, so nobody knows what runs in them. */
  stuck?: boolean;
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** What would end, or null when nothing would be lost: idle and sleeping agents are resumed. */
export function endingText(info: HostInfo): string | null {
  if (info.stuck) return "Terminals that still run end.";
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
export function restartEverythingText(info: HostInfo | null): string {
  if (!info) return "The session host does not answer, so terminals that still run may end.";
  const ending = endingText(info) ?? "No terminal ends.";
  const resumed = info.agents.length ? ` Agents that were open are resumed: ${info.agents.join(", ")}.` : "";
  return `${ending}${resumed}`;
}

export type Step = "install" | "end" | "relaunch";

/** Where "end" stands: on macOS the bundle is replaced first, so a failed install leaves everything running; on Windows the installer ends the app, so everything ends first. */
export function restartSteps(endsKeeper: boolean, mac: boolean): Step[] {
  if (!endsKeeper) return ["install", "relaunch"];
  return mac ? ["install", "end", "relaunch"] : ["end", "install", "relaunch"];
}

/** The question returns by itself when the version found is the one the user put off. */
export const asksAgain = (later: string | null, found: string) => later === found;

/** The terminal keeper of the new version works with the running one only if the release says so with the same protocol. */
export function keeperCompatible(running: unknown, announced: unknown): boolean {
  return typeof running === "number" && typeof announced === "number" && running === announced;
}
