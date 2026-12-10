import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import { useRef, useState } from "react";
import { reveal } from "../../app/commands";
import { closeDialog } from "../../app/store";
import type { Provider } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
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
        <ToggleGroup aria-label="Type" value={[kind]} onValueChange={(v) => v[0] && setKind(v[0] as Provider)} className="flex gap-2">
          {KINDS.map((k) => (
            <Toggle key={k.value} value={k.value} className="flex h-9 flex-1 items-center justify-center gap-2 rounded-sm border border-line-strong hover:bg-hover focus-ring data-pressed:border-accent data-pressed:bg-selected">
              <ProviderIcon provider={k.value} />
              {k.name}
            </Toggle>
          ))}
        </ToggleGroup>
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
        <TextField
          ref={input}
          aria-label="Account name"
          className="w-full"
          placeholder="Name, for example Work"
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && create()}
        />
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
