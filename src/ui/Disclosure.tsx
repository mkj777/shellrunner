import { Collapsible } from "@base-ui/react/collapsible";
import { ChevronRight } from "lucide";
import { type ReactNode, useRef } from "react";
import { Icon } from "./Icon";
import { WarningDot } from "./Parts";

/** A part that is closed until it is needed; opened, it scrolls into view. */
export function Disclosure({ title, warns, children }: { title: string; warns?: boolean; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const show = (open: boolean) => open && requestAnimationFrame(() => root.current?.scrollIntoView({ block: "nearest" }));
  return (
    <Collapsible.Root ref={root} onOpenChange={show}>
      <Collapsible.Trigger className="group flex h-10 w-full items-center gap-1.5 rounded-sm text-left text-ink-muted hover:text-ink focus-ring data-panel-open:text-ink">
        <Icon node={ChevronRight} size={14} className="transition-transform duration-100 group-data-panel-open:rotate-90" />
        {title}
        {warns && <WarningDot />}
      </Collapsible.Trigger>
      <Collapsible.Panel className="pb-2 pl-5">{children}</Collapsible.Panel>
    </Collapsible.Root>
  );
}
