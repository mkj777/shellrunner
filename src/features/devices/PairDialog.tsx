import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { closeDialog } from "../../app/store";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { TextField } from "../../ui/TextField";

export function PairDialog({ address, url, qr }: { address: string; url: string; qr: string }) {
  return (
    <Dialog title="Pair a device" onClose={closeDialog}>
      <DialogBody>
        <p className="mt-0 mb-3 text-sm text-ink-muted">Scan with your iPhone, or paste the link on another computer. Works once, for 5 minutes.</p>
        <div data-qr className="flex justify-center [&_svg]:rounded-md" dangerouslySetInnerHTML={{ __html: qr }} />
        <p className="my-2 text-center font-mono text-xs text-ink-muted">{address}</p>
        <div className="flex items-center gap-2">
          <TextField readOnly aria-label="Pairing link to copy" className="flex-1" value={url} />
          <Button onClick={() => writeText(url)}>Copy link</Button>
        </div>
      </DialogBody>
      <DialogActions>
        <Button variant="primary" onClick={closeDialog}>
          Done
        </Button>
      </DialogActions>
    </Dialog>
  );
}
