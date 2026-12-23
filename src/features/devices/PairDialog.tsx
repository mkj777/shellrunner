import { closeDialog } from "../../app/store";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";

export function PairDialog({ address, code, qr, connected }: { address: string; code: string; qr: string; connected?: string }) {
  if (connected)
    return (
      <Dialog title="Add a device" onClose={closeDialog}>
        <DialogBody>
          <p data-connected className="m-0 text-ok">{connected} joined your group.</p>
        </DialogBody>
        <DialogActions>
          <Button variant="primary" onClick={closeDialog}>
            Done
          </Button>
        </DialogActions>
      </Dialog>
    );
  return (
    <Dialog title="Add a device" onClose={closeDialog}>
      <DialogBody>
        <p className="mt-0 mb-3 text-sm text-ink-muted">Scan it with your iPhone or enter the code on another computer. It works once, for 5 minutes.</p>
        <p className="mt-0 mb-3 text-sm text-ink-muted">The device can then control every terminal in your group. Computers also see each other’s setup, including the keys of MCP servers. All need the same Tailscale account.</p>
        <p data-code className="mt-0 mb-3 text-center font-mono text-3xl font-semibold tracking-widest select-text">{code.slice(0, 3)} {code.slice(3)}</p>
        <div data-qr className="flex justify-center [&_svg]:rounded-md" dangerouslySetInnerHTML={{ __html: qr }} />
        <p className="mt-2 mb-0 text-center font-mono text-xs text-ink-muted">{address}</p>
      </DialogBody>
      <DialogActions>
        <Button variant="primary" onClick={closeDialog}>
          Done
        </Button>
      </DialogActions>
    </Dialog>
  );
}
