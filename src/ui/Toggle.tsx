import { Toggle as Base } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";

interface Props<T extends string> {
  label: string;
  value: T;
  options: { value: T; text: string }[];
  onChange: (value: T) => void;
}

/** Two or three short words in one box, of which one is on. */
export function Toggle<T extends string>({ label, value, options, onChange }: Props<T>) {
  return (
    <ToggleGroup aria-label={label} value={[value]} onValueChange={(v) => v[0] && onChange(v[0] as T)} className="inline-flex shrink-0 items-center gap-0.5 rounded-md border border-line-strong bg-field p-0.5">
      {options.map((o) => (
        <Base key={o.value} value={o.value} className="h-control-sm rounded-sm px-2.5 text-sm text-ink-muted hover:text-ink-secondary focus-ring data-pressed:bg-selected data-pressed:text-ink">
          {o.text}
        </Base>
      ))}
    </ToggleGroup>
  );
}
