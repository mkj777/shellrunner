import { useEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "../../ui/cn";

interface Props {
  wrap: string;
  button: string;
  popup: string;
  label: string;
  title?: string;
  trigger: ReactNode;
  children: (close: () => void) => ReactNode;
}

/** A small menu at its button. It closes with Escape, a click elsewhere or a choice. */
export function Popover({ wrap, button, popup, label, title, trigger, children }: Props) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("pointerdown", away, true);
    box.current?.querySelector<HTMLElement>("[role=dialog] .on, [role=dialog] button")?.focus();
    return () => window.removeEventListener("pointerdown", away, true);
  }, [open]);
  const close = () => {
    setOpen(false);
    opener.current?.focus();
  };
  const keys = (e: React.KeyboardEvent) => {
    if (!open) return;
    if (e.key === "Escape") {
      e.stopPropagation();
      return close();
    }
    const step = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const all = [...box.current!.querySelectorAll<HTMLElement>("[role=dialog] button")];
    all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus();
  };
  return (
    <div ref={box} className={wrap} onKeyDown={keys}>
      <button ref={opener} type="button" className={cn(button, open && "open")} aria-expanded={open} aria-haspopup="dialog" aria-label={label} title={title} onClick={() => setOpen(!open)}>
        {trigger}
      </button>
      {open && (
        <div className={popup} role="dialog" aria-label={label}>
          {children(close)}
        </div>
      )}
    </div>
  );
}
