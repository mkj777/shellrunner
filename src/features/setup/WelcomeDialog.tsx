import { useEffect, useRef, useState } from "react";
import { closeDialog } from "../../app/store";
import type { SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { SectionLabel, StatusDot } from "../../ui/Parts";

const EXAMPLE = "In my-app I want a dark mode switch in the settings.";

/** The first screen after the consent: what to say to Claude, and whether the Claude desktop app is there to say it to. */
export function WelcomeDialog() {
  const done = useRef<HTMLButtonElement>(null);
  const [connected, setConnected] = useState<boolean | null>(null);
  useEffect(() => {
    call<SetupStatus>("setup.status")
      .then((status) => setConnected(status.desktop.state === "connected"))
      .catch(() => setConnected(false));
  }, []);
  return (
    <Dialog title="Hand out your first task" onClose={closeDialog} initialFocus={done} className="w-140">
      <DialogBody>
        <p className="mt-0 mb-3 text-sm">shellrunner starts one agent per task on this computer. The agent brings it all the way to a reviewed, merged result.</p>
        <SectionLabel className="mb-1">Say to Claude</SectionLabel>
        <p data-welcome-example className="mt-0 mb-3 rounded-xs border border-line-strong bg-field px-2.5 py-1.5 text-sm select-text">
          {EXAMPLE}
        </p>
        <SectionLabel className="mb-1">Claude desktop app</SectionLabel>
        <p data-welcome-desktop className="mt-0 mb-2 flex items-center gap-2 text-sm">
          <StatusDot tone={connected ? "ok" : "off"} />
          {connected === null ? "Looking…" : connected ? "Connected to shellrunner." : "Not connected to shellrunner."}
        </p>
        <p className="mt-0 mb-2 text-sm text-ink-muted">This computer and the Claude desktop app must be running. To use it from your phone, open the chat once in the Claude desktop app on this computer and go on with it on the phone.</p>
        {connected === false && (
          <p data-welcome-session className="mt-0 mb-0 text-sm text-ink-muted">
            Without the Claude desktop app, the same works from a Claude session in shellrunner: open a workspace, start Claude there and say the same kind of sentence.
          </p>
        )}
      </DialogBody>
      <DialogActions>
        <Button ref={done} variant="primary" onClick={closeDialog}>
          Got it
        </Button>
      </DialogActions>
    </Dialog>
  );
}
