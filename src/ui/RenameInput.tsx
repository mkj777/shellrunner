import { useEffect, useRef } from "react";
import { cn } from "./cn";

interface Props {
  value: string;
  onChange: (value: string) => void;
  onDone: (keep: boolean) => void;
  className?: string;
}

/** Renaming in place: Enter or leaving keeps the name, Escape drops it. */
export function RenameInput({ value, onChange, onDone, className }: Props) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  return (
    <input
      ref={ref}
      aria-label="New name"
      spellCheck={false}
      value={value}
      className={cn("min-w-0 flex-1 rounded-xs border border-accent bg-field px-1.5 text-ink outline-none", className)}
      onChange={(e) => onChange(e.target.value)}
      onBlur={() => onDone(true)}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") onDone(true);
        if (e.key === "Escape") onDone(false);
      }}
    />
  );
}
