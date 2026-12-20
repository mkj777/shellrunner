import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy } from "lucide";
import { useRef } from "react";
import { closeDialog, finishDialog, openDialog, showError } from "../../app/store";
import { desktopPending } from "../../domain/desktop";
import type { SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { Kbd, SectionLabel } from "../../ui/Parts";

const WELCOMED = "shellrunner.welcomed";

/** What is missing and what shellrunner changes in the account folders, with one consent for all of it. */
export function SetupDialog({ status }: { status: SetupStatus }) {
  const dismiss = useRef<HTMLButtonElement>(null);
  const missing = status.requirements.filter((r) => !r.found);
  const asksDesktop = desktopPending(status);
  const told = status.consented && status.desktop.switchGone;
  const fail = (e: unknown) => showError(String(e));
  const apply = () => {
    finishDialog();
    call("setup.consent", { desktop: status.desktop.found })
      .then(() => {
        if (localStorage.getItem(WELCOMED)) return;
        localStorage.setItem(WELCOMED, "1");
        openDialog({ kind: "welcome" });
      })
      .catch(fail);
  };
  const allow = () => {
    finishDialog();
    call("desktop.allow").catch(fail);
  };
  const understood = () => {
    finishDialog();
    call("desktop.told").catch(fail);
  };
  return (
    <Dialog title="Set up shellrunner" onClose={closeDialog} initialFocus={dismiss} className="w-140">
      <DialogBody>
        {missing.length > 0 && (
          <section className="mb-4">
            <SectionLabel className="mb-2">Missing on this computer</SectionLabel>
            {missing.map((r) => (
              <div key={r.name} className="mb-2">
                <div>{r.name}</div>
                <div className="mt-1 flex items-center gap-2">
                  <Kbd>{r.install}</Kbd>
                  <IconButton label="Copy command" icon={Copy} size="sm" onClick={() => writeText(r.install)} />
                </div>
              </div>
            ))}
          </section>
        )}
        {!status.consented && (
          <section>
            <SectionLabel className="mb-1">What shellrunner changes</SectionLabel>
            <p className="mt-0 mb-2 text-sm text-ink-muted">Lets agents report, hand over and talk to each other. Nothing changes before you agree.</p>
            <ul className="mt-0 mb-3 list-disc pl-4 text-sm [overflow-wrap:anywhere]">
              {status.changes.map((c) => (
                <li key={c}>{c}</li>
              ))}
            </ul>
            <p className="mt-0 text-sm text-ink-muted">Other computers and the iPhone connect only over Tailscale, signed in to the same Tailscale account.</p>
          </section>
        )}
        {asksDesktop && (
          <section data-desktop-consent>
            <SectionLabel className="mb-1">Claude desktop app</SectionLabel>
            <p className="mt-0 mb-0 text-sm">The Claude desktop app is connected to shellrunner. It sees your agents and may pass on your yes to approvals. You can disconnect it at any time in Settings, Agents. Until you allow it, it cannot list or answer approvals.</p>
          </section>
        )}
        {told && !asksDesktop && (
          <section data-desktop-told>
            <SectionLabel className="mb-1">Claude desktop app</SectionLabel>
            <p className="mt-0 mb-0 text-sm">The "Chat session" switch is gone. The Claude desktop app keeps what you allowed: while it is connected it may pass on your yes. You can disconnect it at any time in Settings, Agents.</p>
          </section>
        )}
      </DialogBody>
      <DialogActions>
        <Button ref={dismiss} onClick={closeDialog}>
          {status.consented && !asksDesktop && !told ? "Done" : told && !asksDesktop ? "Close" : "Not now"}
        </Button>
        {!status.consented && (
          <Button variant="primary" onClick={apply}>
            Apply changes
          </Button>
        )}
        {asksDesktop && (
          <Button variant="primary" onClick={allow}>
            Allow
          </Button>
        )}
        {told && !asksDesktop && (
          <Button variant="primary" onClick={understood}>
            Got it
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
