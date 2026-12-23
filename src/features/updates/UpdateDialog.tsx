import { AppWindow, Check, RotateCcw, SquareTerminal, type IconNode } from "lucide";
import { useRef, type ReactNode } from "react";
import { closeDialog, finishDialog } from "../../app/store";
import type { HostInfo } from "../../domain/lifecycle";
import { costOf, endOf, FATE, shorten, type Offer } from "../../domain/update";
import { Button } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";

function Part({ icon, name, state, mark, tone, notes, most, children }: { icon: IconNode; name: string; state: string; mark: IconNode; tone: string; notes: string[]; most: number; children?: ReactNode }) {
  const { shown, more } = shorten(notes, most);
  return (
    <section data-part={name} className="flex flex-col gap-2 py-4 first:pt-0">
      <div className="flex items-center gap-2">
        <Icon node={icon} size={16} className="text-ink-muted" />
        <h3 className="m-0 flex-1 text-base font-semibold">{name}</h3>
        <span className={cn("flex items-center gap-1.5 text-sm", tone)}>
          <Icon node={mark} size={13} />
          {state}
        </span>
      </div>
      {shown.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-1 p-0 text-ink-secondary">
          {shown.map((note) => (
            <li key={note} className="flex gap-2">
              <span aria-hidden className="text-ink-faint">
                –
              </span>
              <span className="min-w-0 [overflow-wrap:anywhere]">{note}</span>
            </li>
          ))}
          {more > 0 && <li className="pl-4 text-ink-muted">and {more} more</li>}
        </ul>
      )}
      {children}
    </section>
  );
}

/** What an update brings and what it does to the terminals. Only one that has something for the terminals offers to restart everything. */
export function UpdateDialog({ offer, info, answer }: { offer: Offer; info: HostInfo | null; answer: (pick: "app" | "everything" | null) => void }) {
  const first = useRef<HTMLButtonElement>(null);
  const { terminals, news } = offer;
  const stays = terminals === "stay" || terminals === "partly";
  const pick = (what: "app" | "everything") => {
    answer(what);
    finishDialog();
  };
  return (
    <Dialog title={`Install ${offer.version}?`} onClose={closeDialog} initialFocus={first}>
      <DialogBody>
        <div className="divide-y divide-line border-b border-line">
          <Part icon={AppWindow} name="App" state="restarts" mark={RotateCcw} tone="text-ink-muted" notes={news.app} most={5} />
          <Part
            icon={SquareTerminal}
            name="Terminals"
            state={stays ? FATE[terminals] : endOf(terminals, info)}
            mark={stays ? Check : RotateCcw}
            tone={stays ? "text-ok" : "text-warn"}
            notes={news.terminals}
            most={3}
          >
            {terminals === "stay" && <p className="m-0 text-ink-muted">No Changes</p>}
            {terminals === "partly" && <p className="m-0 text-sm text-ink-muted">Only Restart everything updates them. {costOf(info)}</p>}
          </Part>
        </div>
      </DialogBody>
      <DialogActions>
        {terminals === "partly" ? <Button onClick={() => pick("everything")}>Restart everything</Button> : <Button ref={stays ? undefined : first} onClick={closeDialog}>Later</Button>}
        {stays ? (
          <Button ref={first} variant="primary" onClick={() => pick("app")}>
            Install
          </Button>
        ) : (
          <Button variant="primary" onClick={() => pick("everything")}>
            End and install
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
