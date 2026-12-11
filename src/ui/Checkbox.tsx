import { Checkbox as Base } from "@base-ui/react/checkbox";
import { Check, Minus } from "lucide";
import { Icon } from "./Icon";

type Props = { label: string; checked: boolean; mixed?: boolean; disabled?: boolean; onChange: (checked: boolean) => void };

export function Checkbox({ label, checked, mixed, disabled, onChange }: Props) {
  return (
    <Base.Root
      aria-label={label}
      checked={checked}
      indeterminate={mixed}
      disabled={disabled}
      onCheckedChange={onChange}
      className="inline-grid size-4 shrink-0 place-items-center rounded-xs border border-line-hover bg-field focus-ring data-checked:border-accent data-checked:bg-accent data-checked:text-accent-ink data-disabled:opacity-35 data-indeterminate:border-accent data-indeterminate:text-accent"
    >
      <Base.Indicator>
        <Icon node={mixed ? Minus : Check} size={12} stroke={2.5} />
      </Base.Indicator>
    </Base.Root>
  );
}
