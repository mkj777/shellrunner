import { Check, X } from "lucide";
import { useRef, useState } from "react";
import { companion, editIdentity } from "../../app/chat";
import { showError } from "../../app/store";
import { PALETTE, SHAPES, type Companion } from "../../domain/chat";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { Modal } from "./Modal";

type Look = Pick<Companion, "shape" | "color">;

export function LookPicker({ look, onChange, size = 20 }: { look: Look; onChange: (look: Look) => void; size?: number }) {
  return (
    <div className="col grow look-picker">
      <div className="picker-grid" role="group" aria-label="Figure">
        {SHAPES.map((s) => (
          <button key={s.id} type="button" className={cn("shape-btn", s.id === look.shape && "chosen")} aria-pressed={s.id === look.shape} title={s.name} aria-label={s.name} onClick={() => onChange({ ...look, shape: s.id })}>
            <Figure shape={s.id} color={look.color} size={size} />
          </button>
        ))}
      </div>
      <div className="picker-grid" role="group" aria-label="Color">
        {PALETTE.map((p) => (
          <button key={p.hex} type="button" className={cn("swatch", p.hex === look.color && "chosen")} style={{ "--sw": p.hex } as React.CSSProperties} aria-pressed={p.hex === look.color} title={p.name} aria-label={p.name} onClick={() => onChange({ ...look, color: p.hex })} />
        ))}
      </div>
    </div>
  );
}

export function IdentityDialog({ id }: { id: string }) {
  const who = companion(id);
  const [look, setLook] = useState<Look>({ shape: who?.shape ?? "dome", color: who?.color ?? PALETTE[0]!.hex });
  const name = useRef<HTMLInputElement>(null);
  if (!who) return null;
  const close = () => editIdentity("");
  const save = async (e: React.FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    const said = (key: string) => String(form.get(key) ?? "").trim();
    try {
      await call("companion.set", { id, ...look, name: said("name"), role: said("role"), scope: said("scope") });
      close();
    } catch (e) {
      showError(String(e));
    }
  };
  return (
    <Modal label={who.main ? "Main companion" : `${who.name}: identity and scope`} onClose={close} initialFocus={name}>
      <div className="dlg-head">
        <div className="row">
          <Figure shape={who.shape} color={who.color} size={24} alive={who.main} />
          <h3>{who.main ? "Main companion" : `${who.name}: identity & scope`}</h3>
        </div>
        <button type="button" className="icon-btn" aria-label="Close" onClick={close}>
          <Icon node={X} size={16} />
        </button>
      </div>
      <form onSubmit={save}>
        <div className="dlg-body">
          <p className="dlg-note">
            <Icon node={Check} size={15} className="tone-ok" />
            <span>
              {who.main
                ? "Your main companion stays fixed and is renamed or restyled only here."
                : `${who.name} knows this name, role and area, keeps all of its tools, and can rename itself when you ask it to in the chat.`}
            </span>
          </p>
          <div className="row dlg-look">
            <Figure shape={look.shape} color={look.color} size={44} alive={who.main} />
            <LookPicker look={look} onChange={setLook} />
          </div>
          <div className="row dlg-pair">
            <label className="dlg-field grow">
              <span>Name</span>
              <input ref={name} name="name" required maxLength={18} defaultValue={who.name} />
            </label>
            <label className="dlg-field grow">
              <span>Role</span>
              <input name="role" required maxLength={36} defaultValue={who.role} />
            </label>
          </div>
          <label className="dlg-field">
            <span>Working scope</span>
            <textarea name="scope" rows={2} required maxLength={300} defaultValue={who.scope} />
          </label>
        </div>
        <div className="dlg-foot">
          <button type="button" className="btn btn-quiet" onClick={close}>
            Cancel
          </button>
          <button type="submit" className="btn btn-primary">
            Save
          </button>
        </div>
      </form>
    </Modal>
  );
}
