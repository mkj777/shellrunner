import { SquareTerminal, Workflow, type IconNode } from "lucide";
import { useRef } from "react";
import { closeDialog, finishDialog } from "../../app/store";
import type { Closing } from "../../domain/families";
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

/** Asks before a workspace closes together with its subagents while one of them works. */
export function CloseDialog({ name, closing, answer }: { name: string; closing: Closing; answer: (yes: boolean) => void }) {
  const ok = useRef<HTMLButtonElement>(null);
  const { subagents, working, itself } = closing;
  const yes = () => {
    answer(true);
    finishDialog();
  };
  return (
    <Dialog title={`Close "${name}"?`} onClose={closeDialog} initialFocus={ok}>
      <DialogBody>
        <ul className="m-0 list-none divide-y divide-line border-b border-line p-0">
          <Row icon={SquareTerminal} name="Workspace" works={itself ? "still working" : ""} />
          <Row icon={Workflow} name={subagents === 1 ? "1 subagent" : `${subagents} subagents`} works={working ? `${working} still working` : ""} />
        </ul>
      </DialogBody>
      <DialogActions>
        <Button onClick={closeDialog}>Cancel</Button>
        <Button ref={ok} variant="primary" onClick={yes}>
          Close all
        </Button>
      </DialogActions>
    </Dialog>
  );
}
