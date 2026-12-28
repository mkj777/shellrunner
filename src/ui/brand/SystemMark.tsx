import type { System } from "../../domain/types";
import apple from "./apple.svg?raw";
import { cn } from "../cn";
import windows from "./windows.svg?raw";

const MARKS: Record<System, string> = { macOS: apple, Windows: windows };

/** The mark of the operating system a computer runs, green while it is online. */
export function SystemMark({ system, online, size = 12 }: { system: System; online: boolean; size?: number }) {
  return <span role="img" aria-label={system} data-system={system} data-tone={online ? "ok" : "off"} className={cn("inline-flex shrink-0 [&>svg]:size-full", online ? "text-ok" : "text-ink-faint")} style={{ width: size, height: size }} dangerouslySetInnerHTML={{ __html: MARKS[system] }} />;
}
