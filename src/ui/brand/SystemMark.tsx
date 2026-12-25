import type { System } from "../../domain/types";
import apple from "./apple.svg?raw";
import windows from "./windows.svg?raw";

const MARKS: Record<System, string> = { macOS: apple, Windows: windows };

/** The mark of the operating system a computer runs. */
export function SystemMark({ system, size = 12 }: { system: System; size?: number }) {
  return <span role="img" aria-label={system} data-system={system} className="inline-flex shrink-0 text-system [&>svg]:size-full" style={{ width: size, height: size }} dangerouslySetInnerHTML={{ __html: MARKS[system] }} />;
}
