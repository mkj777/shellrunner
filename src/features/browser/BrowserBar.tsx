import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, ArrowRight, ExternalLink, RefreshCw, X } from "lucide";
import { useState } from "react";
import { toUrl } from "../../domain/url";
import { IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { TextField } from "../../ui/TextField";
import type { BrowserView } from "./BrowserView";

export function BrowserBar({ view, onClose }: { view: BrowserView; onClose: () => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const act = (action: "back" | "forward" | "reload") => invoke("browser_action", { label: view.label, action }).catch(() => {});
  return (
    <div className="flex h-9 items-center gap-0.5 border-b border-line bg-chrome px-1.5">
      <IconButton label="Back" icon={ArrowLeft} size="sm" tipSide="top" onClick={() => act("back")} />
      <IconButton label="Forward" icon={ArrowRight} size="sm" tipSide="top" onClick={() => act("forward")} />
      <IconButton label="Reload" icon={RefreshCw} size="sm" tipSide="top" className={cn(view.isLoading && "[&>svg]:animate-spin")} onClick={() => act("reload")} />
      <TextField
        aria-label="Address"
        placeholder="Address or search"
        className="mx-1.5 h-6 flex-1 font-mono text-xs"
        value={draft ?? view.url}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setDraft(e.currentTarget.value)}
        onBlur={() => setDraft(null)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            view.navigate(toUrl(e.currentTarget.value));
            setDraft(null);
            invoke("browser_focus", { label: view.label }).catch(() => {});
          } else if (e.key === "Escape") {
            setDraft(null);
            e.currentTarget.blur();
          }
        }}
      />
      <IconButton label="Open in default browser" icon={ExternalLink} size="sm" tipSide="top" onClick={() => openUrl(view.url)} />
      <IconButton label="Close browser" icon={X} size="sm" tipSide="top" onClick={onClose} />
    </div>
  );
}
