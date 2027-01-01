import { AppWindow, SquareTerminal, X, type IconNode } from "lucide";
import { useEffect } from "react";
import { useApp } from "../../app/store";
import { hideUpdate, installNow, refreshOffer } from "../../app/updates";
import { FATE } from "../../domain/update";
import { Button, IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";

function Part({ icon, name, state, tone }: { icon: IconNode; name: string; state: string; tone: string }) {
  return (
    <div data-part={name} className="flex items-center gap-2">
      <Icon node={icon} size={14} className="text-ink-muted" />
      <span className="flex-1">{name}</span>
      <span className={tone}>{state}</span>
    </div>
  );
}

/** The hint in the sidebar while an update waits: what it does to the app and to the terminals, before anything is clicked. */
export function UpdateBar() {
  const { update, link, host } = useApp();
  const { version, offer } = update;
  const stuck = !!host?.stuck;
  useEffect(() => {
    if (version) refreshOffer();
  }, [version, link, stuck]);
  if (!version || version === update.hidden) return null;
  const stays = offer?.terminals === "stay" || offer?.terminals === "partly";
  return (
    <section data-update className="flex shrink-0 flex-col gap-2 border-t border-line px-3 py-2.5 text-sm">
      <div className="flex items-start gap-2">
        <div className={cn("min-w-0 flex-1 [overflow-wrap:anywhere]", !update.status && "font-semibold")}>{update.status ?? `shellrunner ${version}`}</div>
        {!update.installing && <IconButton label="Dismiss" icon={X} size="xs" onClick={hideUpdate} />}
      </div>
      <Part icon={AppWindow} name="App" state="new version" tone="text-ink-muted" />
      {offer && <Part icon={SquareTerminal} name="Terminals" state={FATE[offer.terminals]} tone={stays ? "text-ok" : "text-warn"} />}
      <Button variant={stays ? "primary" : "secondary"} size="sm" className="mt-0.5 w-full" disabled={update.installing} onClick={installNow}>
        Install
      </Button>
    </section>
  );
}
