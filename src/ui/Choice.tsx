import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import type { ReactNode } from "react";

type Props<T extends string> = { label: string; value: T; options: { value: T; content: ReactNode }[]; onChange: (value: T) => void };

/** Two or three buttons as one choice. */
export function Choice<T extends string>({ label, value, options, onChange }: Props<T>) {
  return (
    <ToggleGroup aria-label={label} value={[value]} onValueChange={(v) => v[0] && onChange(v[0] as T)} className="flex gap-2">
      {options.map((o) => (
        <Toggle key={o.value} value={o.value} className="flex h-9 flex-1 items-center justify-center gap-2 rounded-sm border border-line-strong hover:bg-hover focus-ring data-pressed:border-accent data-pressed:bg-selected">
          {o.content}
        </Toggle>
      ))}
    </ToggleGroup>
  );
}
