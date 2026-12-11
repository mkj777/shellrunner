import type { Provider } from "../../domain/types";
import { cn } from "../cn";
import claude from "./claude.svg?raw";
import codex from "./codex.svg?raw";

const MARKS = { claude, codex };
const NAMES = { claude: "Claude", codex: "Codex" };

/** The mark of the provider an account or agent belongs to. */
export function ProviderIcon({ provider, size = 14, className }: { provider: Provider; size?: number; className?: string }) {
  return (
    <span
      role="img"
      aria-label={NAMES[provider]}
      data-provider={provider}
      className={cn("inline-flex shrink-0 [&>svg]:size-full", provider === "codex" && "text-ink", className)}
      style={{ width: size, height: size }}
      dangerouslySetInnerHTML={{ __html: MARKS[provider] }}
    />
  );
}
