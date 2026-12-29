import { SquareTerminal, Workflow, type IconNode } from "lucide";
import { useRef } from "react";
import { closeDialog, finishDialog } from "../../app/store";
import type { CloseAnswer, Closing } from "../../domain/families";
import { Button } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";

function Row({ icon, name, works }: { icon: IconNode; name: string; works: string }) {
  return (
    <li className="flex items-center gap-2 py-3 first:pt-0">
      <Icon node={icon} size={16} className="text-ink-muted" />
      <span className="flex-1 font-semibold">{name}</span>
      <span className={cn("text-sm", works ? "text-warn" : "text-ink-muted")}>{works || "not working"}</span>
    </li>
  );
}

/** Asks whether the subagents of a workspace that closes stay open or close with it. */
export function CloseDialog({ name, closing, answer }: { name: string; closing: Closing; answer: (which: CloseAnswer) => void }) {
  const ok = useRef<HTMLButtonElement>(null);
  const { subagents, working, itself } = closing;
  const pick = (which: CloseAnswer) => {
    answer(which);
    finishDialog();
  };
  return (
    <Dialog title={`Close "${name}"?`} onClose={closeDialog} initialFocus={ok} className="w-130">
      <DialogBody>
        <ul className="m-0 list-none divide-y divide-line border-b border-line p-0">
          <Row icon={SquareTerminal} name="Workspace" works={itself ? "still working" : ""} />
          <Row icon={Workflow} name={subagents === 1 ? "1 subagent" : `${subagents} subagents`} works={working ? `${working} still working` : ""} />
        </ul>
        <p className="mt-3 mb-0 text-ink-secondary">{subagents === 1 ? "The subagent" : "The subagents"} can stay open in the sidebar and keep running.</p>
      </DialogBody>
      <DialogActions>
        <Button onClick={closeDialog}>Cancel</Button>
        <Button onClick={() => pick("all")}>Close all</Button>
        <Button ref={ok} variant="primary" onClick={() => pick("alone")}>
          Close workspace
        </Button>
      </DialogActions>
    </Dialog>
  );
}
