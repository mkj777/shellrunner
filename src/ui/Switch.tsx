import { Switch as Base } from "@base-ui/react/switch";

export function Switch({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange: (on: boolean) => void; disabled?: boolean }) {
  return (
    <Base.Root
      aria-label={label}
      checked={checked}
      disabled={disabled}
      onCheckedChange={onChange}
      className="relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-sm bg-track p-0.5 focus-ring data-checked:bg-accent data-disabled:opacity-45"
    >
      <Base.Thumb className="block size-3.5 rounded-xs bg-ink transition-transform duration-100 data-checked:translate-x-3.5 data-checked:bg-accent-ink" />
    </Base.Root>
  );
}
