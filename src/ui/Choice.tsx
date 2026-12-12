import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import type { ReactNode } from "react";
import { cn } from "./cn";

type Props<T extends string> = {
  label: string;
  value: T | null;
  options: { value: T; content: ReactNode; disabled?: boolean; danger?: boolean }[];
  onChange: (value: T) => void;
  /** Lets a second click on the chosen button undo the choice. */
  onClear?: () => void;
};

/** Two or three buttons as one choice. */
export function Choice<T extends string>({ label, value, options, onChange, onClear }: Props<T>) {
  return (
    <ToggleGroup aria-label={label} value={value === null ? [] : [value]} onValueChange={(v) => (v[0] ? onChange(v[0] as T) : onClear?.())} className="flex gap-2">
      {options.map((o) => (
        <Toggle
          key={o.value}
          value={o.value}
          disabled={o.disabled}
          className={cn(
            "flex h-9 flex-1 items-center justify-center gap-2 rounded-sm border border-line-strong px-2 hover:bg-hover focus-ring disabled:opacity-45",
            o.danger ? "data-pressed:border-danger data-pressed:bg-danger/10 data-pressed:text-danger" : "data-pressed:border-accent data-pressed:bg-selected",
          )}
        >
          {o.content}
        </Toggle>
      ))}
    </ToggleGroup>
  );
}
