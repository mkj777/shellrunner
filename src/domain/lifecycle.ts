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
  if (info.stuck) return "Your terminals end.";
  const parts: string[] = [];
  if (info.terminals) parts.push(`${plural(info.terminals, "terminal")} ${info.terminals === 1 ? "ends" : "end"}.`);
  if (info.working) parts.push(`${plural(info.working, "agent")} ${info.working === 1 ? "is" : "are"} interrupted.`);
  return parts.join(" ") || null;
}

export const quitQuestion = endingText;

/** What "Restart everything" ends and how many agents are resumed. */
export function restartEverythingText(info: HostInfo | null): string {
  if (!info || info.stuck) return "Your terminals end.";
  const agents = info.agents.length;
  return `${info.terminals ? `${plural(info.terminals, "terminal")} ${info.terminals === 1 ? "ends" : "end"}.` : "No terminal ends."}${agents ? ` ${plural(agents, "agent")} ${agents === 1 ? "continues its session" : "continue their sessions"}.` : ""}`;
}

export type Step = "install" | "end" | "relaunch";

/** Where "end" stands: on macOS the bundle is replaced first, so a failed install leaves everything running; on Windows the installer ends the app, so everything ends first. */
export function restartSteps(endsKeeper: boolean, mac: boolean): Step[] {
  if (!endsKeeper) return ["install", "relaunch"];
  return mac ? ["install", "end", "relaunch"] : ["end", "install", "relaunch"];
}

/** The question returns by itself when the version found is the one the user put off. */
export const asksAgain = (later: string | null, found: string) => later === found;
