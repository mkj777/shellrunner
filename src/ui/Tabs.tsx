import { Tabs } from "@base-ui/react/tabs";
import type { IconNode } from "lucide";
import type { ReactNode } from "react";
import { Icon } from "./Icon";

export type TabSection = { id: string; name: string; icon: IconNode; content: ReactNode };

/** Sections listed on the left, one of them shown on the right. */
export function SideTabs({ sections, initial }: { sections: TabSection[]; initial?: string }) {
  return (
    <Tabs.Root defaultValue={initial ?? sections[0].id} orientation="vertical" className="flex min-h-0 flex-1">
      <Tabs.List className="flex w-40 shrink-0 flex-col border-r border-line py-2">
        {sections.map((s) => (
          <Tabs.Tab
            key={s.id}
            value={s.id}
            className="flex h-9 shrink-0 items-center gap-2.5 pr-3 pl-4 text-left text-ink-muted outline-none hover:bg-hover hover:text-ink focus-visible:bg-hover data-active:cursor-bar data-active:bg-selected data-active:text-ink"
          >
            <Icon node={s.icon} size={15} />
            {s.name}
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {sections.map((s) => (
        <Tabs.Panel key={s.id} value={s.id} aria-label={s.name} className="min-w-0 flex-1 overflow-y-auto px-5 py-3 outline-none scroll-thin">
          {s.content}
        </Tabs.Panel>
      ))}
    </Tabs.Root>
  );
}
