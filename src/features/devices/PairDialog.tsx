import { closeDialog } from "../../app/store";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";

export function PairDialog({ address, code, qr, connected }: { address: string; code: string; qr: string; connected?: string }) {
  if (connected)
    return (
      <Dialog title="Pair a device" onClose={closeDialog}>
        <DialogBody>
          <p data-connected className="m-0 text-ok">Connected to {connected}.</p>
        </DialogBody>
        <DialogActions>
          <Button variant="primary" onClick={closeDialog}>
            Done
          </Button>
        </DialogActions>
      </Dialog>
    );
  return (
    <Dialog title="Pair a device" onClose={closeDialog}>
      <DialogBody>
        <p className="mt-0 mb-3 text-sm text-ink-muted">Scan with your iPhone, or enter the code on another computer. Works once, for 5 minutes. Two computers can then use each other's terminals and compare their setups, including MCP servers and their keys.</p>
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
