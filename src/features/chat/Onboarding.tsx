import { useEffect, useRef, useState } from "react";
import { showError } from "../../app/store";
import { PALETTE, SHAPES } from "../../domain/chat";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";
import { Figure } from "./Figure";

/** The first thing in the chat view: the user chooses the figure, color and name of their main companion. */
export function Onboarding() {
  const [shape, setShape] = useState(SHAPES[0]!.id);
  const [color, setColor] = useState(PALETTE[0]!.hex);
  const [busy, setBusy] = useState(false);
  const name = useRef<HTMLInputElement>(null);
  useEffect(() => name.current?.select(), []);
  const choose = async (e: React.FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    setBusy(true);
    try {
      await call("companion.main", { shape, color, name: name.current!.value.trim() });
    } catch (e) {
      showError(String(e));
      setBusy(false);
    }
  };
  return (
    <main className="onb-stage" style={{ "--onb-color": color } as React.CSSProperties}>
      <div className="onb-aura" />
      <form className="onb-card" onSubmit={choose}>
        <div className="onb-hero">
          <span className="onb-hero-glow" />
          <Figure shape={shape} color={color} size={78} alive />
        </div>
        <h1>Choose, trust me this is important</h1>
        <p className="onb-sub">Can be changed later in Settings.</p>
        <div className="onb-shapes" role="group" aria-label="Figure">
          {SHAPES.map((s) => (
            <button key={s.id} type="button" className={cn("onb-shape-tile", s.id === shape && "chosen")} aria-pressed={s.id === shape} onClick={() => setShape(s.id)}>
              <Figure shape={s.id} color={color} size={34} alive />
              <span>{s.name}</span>
            </button>
          ))}
        </div>
        <div className="onb-swatches" role="group" aria-label="Color">
          {PALETTE.map((p) => (
            <button key={p.hex} type="button" className={cn("swatch", p.hex === color && "chosen")} style={{ "--sw": p.hex } as React.CSSProperties} aria-pressed={p.hex === color} title={p.name} aria-label={p.name} onClick={() => setColor(p.hex)} />
          ))}
        </div>
        <div className="onb-form">
          <input ref={name} className="onb-name-input" required maxLength={18} defaultValue="Kora" placeholder="Companion name" aria-label="Companion name" />
          <button type="submit" className="btn btn-primary onb-go" disabled={busy}>
            Continue
          </button>
        </div>
      </form>
    </main>
  );
}
