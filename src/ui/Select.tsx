import { Select as Base } from "@base-ui/react/select";
import { Check, ChevronDown } from "lucide";
import { Icon } from "./Icon";

export function Select<T extends string | number>({ label, value, options, onChange }: { label: string; value: T; options: { value: T; text: string }[]; onChange: (value: T) => void }) {
  return (
    <Base.Root items={options.map((o) => ({ value: o.value, label: o.text }))} value={value} onValueChange={(v) => v !== null && onChange(v as T)}>
      <Base.Trigger aria-label={label} className="inline-flex h-control min-w-24 items-center justify-between gap-2 rounded-sm border border-line-strong bg-field pr-2 pl-2.5 hover:border-line-hover focus-ring">
        <Base.Value />
        <Base.Icon className="text-ink-muted">
          <Icon node={ChevronDown} size={14} />
        </Base.Icon>
      </Base.Trigger>
      <Base.Portal>
        <Base.Positioner sideOffset={4} alignItemWithTrigger={false} className="layer-popup">
          <Base.Popup className="min-w-(--anchor-width) rounded-md border border-line-strong bg-overlay p-1 shadow-overlay outline-none">
            {options.map((o) => (
              <Base.Item key={o.value} value={o.value} className="flex h-control items-center justify-between gap-3 rounded-sm px-2 outline-none data-highlighted:bg-selected">
                <Base.ItemText>{o.text}</Base.ItemText>
                <Base.ItemIndicator className="text-accent">
                  <Icon node={Check} size={14} />
                </Base.ItemIndicator>
              </Base.Item>
            ))}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
