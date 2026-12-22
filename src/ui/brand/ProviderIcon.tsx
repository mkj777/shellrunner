import type { CliKind } from "../../domain/types";
import { cn } from "../cn";
import antigravity from "./antigravity.svg?raw";
import claude from "./claude.svg?raw";
import codex from "./codex.svg?raw";
import copilot from "./copilot.svg?raw";
import cursor from "./cursor.svg?raw";
import hermes from "./hermes.png";
import opencode from "./opencode.svg?raw";
import pi from "./pi.svg?raw";

const MARKS: Record<CliKind, string> = { claude, codex, antigravity, copilot, cursor, opencode, pi, hermes: `<img src="${hermes}" alt="">` };
export const NAMES: Record<CliKind, string> = { claude: "Claude", codex: "Codex", antigravity: "Antigravity", copilot: "GitHub Copilot", cursor: "Cursor", opencode: "OpenCode", pi: "Pi", hermes: "Hermes" };

/** The mark of the provider an account, an agent or a CLI belongs to. */
export function ProviderIcon({ provider, size = 14, className }: { provider: CliKind; size?: number; className?: string }) {
  return (
    <span
      role="img"
      aria-label={NAMES[provider]}
      data-provider={provider}
      className={cn("inline-flex shrink-0 [&>*]:size-full", provider !== "claude" && "text-ink", className)}
      style={{ width: size, height: size }}
      dangerouslySetInnerHTML={{ __html: MARKS[provider] }}
    />
  );
}
