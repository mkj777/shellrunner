import { useEffect, useRef, useState } from "react";
import { closeDialog, openDialog, showError, useApp } from "../../app/store";
import type { HeldCall } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { Dialog, DialogBody } from "../../ui/Dialog";
import { Badge, StatusDot } from "../../ui/Parts";

function Entry({ held }: { held: HeldCall }) {
  const [busy, setBusy] = useState(false);
  const decide = (yes: boolean) => {
    setBusy(true);
    call("calls.decide", { id: held.id, yes })
      .catch((e) => showError(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <li data-call={held.kind} className="py-4 first:pt-0 last:pb-0">
      <div className="flex items-baseline gap-2">
        <span className="min-w-0 flex-1 font-medium [overflow-wrap:anywhere]">
          {held.kind === "prompt" ? "Permission prompt" : "Blocked by auto mode"}: {held.tool}
        </span>
        <span className="shrink-0 text-sm text-ink-muted">{held.workspace}</span>
      </div>
      <div className="font-mono text-xs [overflow-wrap:anywhere] text-ink-muted select-text">
        {held.cwd}
      </div>
      {held.reason && <p className="mt-2 mb-0 text-sm [overflow-wrap:anywhere] select-text">Reason: {held.reason}</p>}
      {held.about && <p className="mt-2 mb-0 text-sm [overflow-wrap:anywhere] text-ink-muted select-text">The agent says: {held.about}</p>}
      <pre className="my-2 rounded-xs bg-field px-2 py-1 font-mono text-xs [overflow-wrap:anywhere] whitespace-pre-wrap select-text">{held.call}</pre>
      {held.cut && <p className="mt-0 mb-2 text-sm text-ink-muted">Too long to be shown in full, so it can only be allowed in the terminal.</p>}
      <div className="flex gap-2">
        <Button size="sm" variant="primary" disabled={busy || held.cut} onClick={() => decide(true)}>
          Approve once
        </Button>
        <Button size="sm" disabled={busy} onClick={() => decide(false)}>
          Deny
        </Button>
      </div>
    </li>
  );
}

/** The tool calls Claude Code holds on this computer, each with the user's yes or no. */
export function CallsDialog() {
  const { host } = useApp();
  const body = useRef<HTMLDivElement>(null);
  const calls = host?.calls ?? [];
  const none = calls.length === 0;
  useEffect(() => {
    if (none) closeDialog();
  }, [none]);
  return (
    <Dialog title="Waiting for your answer" onClose={closeDialog} initialFocus={body} className="w-150">
      <DialogBody>
        <div ref={body} tabIndex={-1} className="outline-none">
          <ul className="m-0 list-none divide-y divide-line p-0">
            {calls.map((held) => (
              <Entry key={held.id} held={held} />
            ))}
          </ul>
        </div>
      </DialogBody>
    </Dialog>
  );
}

/** The line in the sidebar while calls wait. */
export function CallsBar() {
  const { host } = useApp();
  const count = host?.calls?.length ?? 0;
  if (!count) return null;
  return (
    <button type="button" data-calls-bar className="flex shrink-0 items-center gap-2 border-t border-line py-2 pr-2 pl-3 text-left text-sm hover:bg-hover focus-ring" onClick={() => openDialog({ kind: "calls" })}>
      <StatusDot tone="unread" />
      <span className="min-w-0 flex-1 truncate">{count === 1 ? "1 call waits for you" : `${count} calls wait for you`}</span>
      <Badge>{count}</Badge>
    </button>
  );
}
