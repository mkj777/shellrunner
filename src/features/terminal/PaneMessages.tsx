import { MessageSquare, X } from "lucide";
import { app, changed, useApp } from "../../app/store";
import { IconButton } from "../../ui/Button";
import { Icon } from "../../ui/Icon";

/** What other agents sent this terminal, until Claude has read it. */
export function PaneMessages({ tab }: { tab: string }) {
  const messages = useApp().messages.get(tab);
  if (!messages?.length) return null;
  const hide = (index: number) => {
    app.messages.set(
      tab,
      messages.filter((_, i) => i !== index),
    );
    changed();
  };
  return (
    <div className="pointer-events-none absolute top-2 right-2 layer-notice flex w-85 max-w-[calc(100%-1rem)] flex-col gap-1.5">
      {messages.map((m, i) => (
        <div key={i} role="status" className="pointer-events-auto cursor-bar rounded-sm border border-line-strong bg-overlay py-2 pr-2 pl-3 text-sm shadow-overlay">
          <div className="flex items-center gap-1.5">
            <Icon node={MessageSquare} size={14} className="text-accent" />
            <span className="min-w-0 flex-1 truncate font-semibold">{m.from}</span>
            <IconButton label="Hide" icon={X} size="xs" onClick={() => hide(i)} />
          </div>
          <div className="mt-1 line-clamp-4 whitespace-pre-wrap [overflow-wrap:anywhere]">{m.text}</div>
          <div className="mt-1 text-xs text-ink-muted">{m.hint}</div>
        </div>
      ))}
    </div>
  );
}
