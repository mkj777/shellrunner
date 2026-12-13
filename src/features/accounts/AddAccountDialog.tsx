import { useRef, useState } from "react";
import { reveal } from "../../app/commands";
import { closeDialog } from "../../app/store";
import type { Provider } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Choice } from "../../ui/Choice";
import { Dialog, DialogActions, DialogBody } from "../../ui/Dialog";
import { Kbd } from "../../ui/Parts";
import { TextField } from "../../ui/TextField";

const KINDS: { value: Provider; name: string }[] = [
  { value: "claude", name: "Claude Code" },
  { value: "codex", name: "Codex" },
];

export function AddAccountDialog() {
  const [kind, setKind] = useState<Provider>("claude");
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const input = useRef<HTMLInputElement>(null);

  const create = async () => {
    if (!name.trim()) return input.current?.focus();
    try {
      const made = await call<{ workspace: string; tab: string }>("account.add", { name: name.trim(), kind });
      closeDialog();
      reveal(made);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <Dialog title="Add account" onClose={closeDialog} initialFocus={input}>
      <DialogBody>
        <Choice
          label="Type"
          value={kind}
          onChange={setKind}
          options={KINDS.map((k) => ({
            value: k.value,
            content: (
              <>
                <ProviderIcon provider={k.value} />
                {k.name}
              </>
            ),
          }))}
        />
        <p className="mt-3 mb-4 text-sm text-ink-muted">
          {kind === "codex" ? (
            <>
              Opens a workspace and runs <Kbd>codex login</Kbd>. Takes tasks from Claude.
            </>
          ) : (
            <>
              Opens a workspace with Claude Code. Log in with <Kbd>/login</Kbd> if it does not ask.
            </>
          )}
        </p>
        <label htmlFor="account-name" className="mb-1.5 block text-sm font-semibold">
          Name this account in shellrunner
        </label>
        <TextField
          ref={input}
          id="account-name"
          aria-label="Account name"
          className="w-full"
          placeholder="For example Work or Private"
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && create()}
        />
        <p className="mt-1.5 mb-0 text-xs text-ink-muted">Only a label to tell your accounts apart, not your username or email.</p>
        {error && <p className="mt-2 mb-0 text-sm text-danger">{error}</p>}
      </DialogBody>
      <DialogActions>
        <Button onClick={closeDialog}>Cancel</Button>
        <Button variant="primary" onClick={create}>
          Add and log in
        </Button>
      </DialogActions>
    </Dialog>
  );
}
