import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy } from "lucide";
import { useRef, useState } from "react";
import { closeDialog, finishDialog, showError } from "../../app/store";
import type { SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { Kbd, SectionLabel, SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

/** What is missing and what shellrunner changes in the account folders. */
export function SetupDialog({ status }: { status: SetupStatus }) {
  const [allowTools, setAllowTools] = useState(false);
  const dismiss = useRef<HTMLButtonElement>(null);
  const missing = status.requirements.filter((r) => !r.found);
  const apply = () => {
    finishDialog();
    call("setup.consent", { allowTools }).catch((e) => showError(String(e)));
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
            <p className="mt-0 mb-3 text-sm text-ink-muted">Other computers and the iPhone connect only over Tailscale, signed in to the same Tailscale account.</p>
            <div className="border-t border-line">
              <SettingRow title="Allow the shellrunner tools" hint="Agents use them without asking each time">
                <Switch label="Allow the shellrunner tools" checked={allowTools} onChange={setAllowTools} />
              </SettingRow>
            </div>
          </section>
        )}
      </DialogBody>
      <DialogActions>
        <Button ref={dismiss} onClick={closeDialog}>
          {status.consented ? "Done" : "Not now"}
        </Button>
        {!status.consented && (
          <Button variant="primary" onClick={apply}>
            Apply changes
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
