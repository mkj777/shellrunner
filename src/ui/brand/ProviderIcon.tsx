import type { CliKind } from "../../domain/types";
import { cn } from "../cn";
import antigravityColor from "./antigravity-color.svg";
import antigravity from "./antigravity.svg?raw";
import claude from "./claude.svg?raw";
import codexColor from "./codex-color.svg";
import codex from "./codex.svg?raw";
import copilot from "./copilot.svg?raw";
import cursor from "./cursor.svg?raw";
import hermes from "./hermes.png";
import opencode from "./opencode.svg?raw";
import pi from "./pi.svg?raw";

const img = (src: string) => `<img src="${src}" alt="">`;
const MARKS: Record<CliKind, string> = { claude, codex: img(codexColor), antigravity: img(antigravityColor), copilot, cursor, opencode, pi, hermes: img(hermes) };
/** The marks that take the color of the text, where that differs from `MARKS`. */
const PLAIN: Partial<Record<CliKind, string>> = { codex, antigravity };
export const NAMES: Record<CliKind, string> = { claude: "Claude", codex: "Codex", antigravity: "Antigravity", copilot: "GitHub Copilot", cursor: "Cursor", opencode: "OpenCode", pi: "Pi", hermes: "Hermes" };

/** The mark of the provider an account, an agent or a CLI belongs to; `plain` draws it in the color of the text. */
export function ProviderIcon({ provider, size = 14, plain, className }: { provider: CliKind; size?: number; plain?: boolean; className?: string }) {
  return (
    <span
      role="img"
      aria-label={NAMES[provider]}
      data-provider={provider}
      className={cn("inline-flex shrink-0 [&>*]:size-full", provider !== "claude" && "text-ink", plain && "[&_path]:fill-current", className)}
      style={{ width: size, height: size }}
      dangerouslySetInnerHTML={{ __html: (plain && PLAIN[provider]) || MARKS[provider] }}
    />
  );
}
