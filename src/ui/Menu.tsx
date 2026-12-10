import { Menu as Base } from "@base-ui/react/menu";
import { Check, type IconNode } from "lucide";
import { useMemo, type Ref } from "react";
import { cn } from "./cn";
import { Icon } from "./Icon";

export type MenuItem =
  | { text: string; action: () => void; icon?: IconNode | null; hint?: string; enabled?: boolean; danger?: boolean; checked?: boolean }
  | "-";

interface Props {
  x: number;
  y: number;
  items: MenuItem[];
  onPick: (action: () => void) => void;
  onClose: () => void;
  popupRef?: Ref<HTMLDivElement>;
}

/** A menu at a point of the window, for right clicks and "more" buttons. */
export function PointMenu({ x, y, items, onPick, onClose, popupRef }: Props) {
  const anchor = useMemo(() => ({ getBoundingClientRect: () => DOMRect.fromRect({ x, y, width: 0, height: 0 }) }), [x, y]);
  const marks = items.some((i) => i !== "-" && (i.icon || i.checked !== undefined));
  return (
    <Base.Root open modal={false} onOpenChange={(open) => !open && onClose()}>
      <Base.Portal>
        <Base.Positioner anchor={anchor} side="bottom" align="start" sideOffset={0} collisionPadding={6} className="layer-popup">
          <Base.Popup ref={popupRef} finalFocus={false} className="max-w-90 min-w-55 rounded-md border border-line-strong bg-overlay p-1 shadow-overlay outline-none">
            {items.map((item, i) =>
              item === "-" ? (
                <Base.Separator key={i} className="mx-1.5 my-1 h-px bg-line-strong first:hidden last:hidden" />
              ) : (
                <Base.Item
                  key={i}
                  disabled={item.enabled === false}
                  onClick={() => onPick(item.action)}
                  className={cn("flex h-control w-full items-center gap-2 rounded-sm pr-2 pl-1.5 outline-none data-disabled:text-ink-faint data-highlighted:bg-selected", item.danger && "text-danger")}
                >
                  {marks && (
                    <span className={cn("grid w-4 shrink-0 place-items-center", item.checked ? "text-accent" : item.danger ? "text-danger" : "text-ink-muted")}>
                      {item.checked ? <Icon node={Check} size={15} /> : item.icon && <Icon node={item.icon} size={15} />}
                    </span>
                  )}
                  <span className="min-w-0 flex-1 truncate">{item.text}</span>
                  {item.hint && <span className="ml-4 font-mono text-micro text-ink-faint">{item.hint}</span>}
                </Base.Item>
              ),
            )}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
