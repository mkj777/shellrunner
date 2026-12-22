import { Tabs } from "@base-ui/react/tabs";
import type { IconNode } from "lucide";
import type { ReactNode, RefObject } from "react";
import { Icon } from "./Icon";
import { WarningDot } from "./Parts";

export type TabSection = { id: string; name: string; icon: IconNode; warns?: boolean; content: ReactNode };

/** Sections listed on the left, one of them shown on the right; `firstTab` gets the tab that is open at first. */
export function SideTabs({ sections, firstTab }: { sections: TabSection[]; firstTab?: RefObject<HTMLElement | null> }) {
  return (
    <Tabs.Root defaultValue={sections[0].id} orientation="vertical" className="flex min-h-0 flex-1">
      <Tabs.List activateOnFocus className="flex w-54 shrink-0 flex-col border-r border-line py-2">
        {sections.map((s, i) => (
          <Tabs.Tab
            key={s.id}
            ref={i === 0 ? (firstTab as RefObject<HTMLButtonElement | null>) : undefined}
            value={s.id}
            className="flex h-8 shrink-0 items-center gap-2.5 pr-3 pl-4 text-left text-ink-muted outline-none hover:bg-hover hover:text-ink focus-visible:-outline-offset-2 focus-visible:outline-2 focus-visible:outline-accent data-active:cursor-bar data-active:bg-selected data-active:text-ink"
          >
            <Icon node={s.icon} size={15} />
            <span className="flex-1 whitespace-nowrap">{s.name}</span>
            {s.warns && <WarningDot />}
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {sections.map((s) => (
        <Tabs.Panel key={s.id} value={s.id} tabIndex={-1} className="min-w-0 flex-1 overflow-y-auto px-5 py-2 outline-none scroll-thin">
          {s.content}
        </Tabs.Panel>
      ))}
    </Tabs.Root>
  );
}
