import { Tooltip } from "@base-ui/react/tooltip";
import { Info } from "lucide";
import { type ReactElement, type ReactNode, type Ref, useCallback, useId } from "react";
import { Icon } from "./Icon";

export const TooltipProvider = ({ children }: { children: ReactNode }) => <Tooltip.Provider delay={450}>{children}</Tooltip.Provider>;

const Bubble = ({ side, popup, children }: { side: "top" | "bottom" | "right"; popup?: Ref<HTMLDivElement>; children: ReactNode }) => (
  <Tooltip.Portal>
    <Tooltip.Positioner side={side} sideOffset={6} collisionPadding={6} className="layer-tooltip">
      <Tooltip.Popup ref={popup} className="max-w-70 rounded-sm border border-line-strong bg-overlay px-2 py-1 text-sm text-ink shadow-overlay">{children}</Tooltip.Popup>
    </Tooltip.Positioner>
  </Tooltip.Portal>
);

interface TipProps {
  label?: ReactNode;
  side?: "top" | "bottom" | "right";
  onOpenChange?: (open: boolean) => void;
  /** Where it lies while it is open, for what has to make room. */
  onPlace?: (rect: DOMRect | null) => void;
  children: ReactElement<Record<string, unknown>>;
}

/** Names what an element does, in the app's own style instead of the system's. */
export function Tip({ label, side = "bottom", onOpenChange, onPlace, children }: TipProps) {
  const popup = useCallback(
    (el: HTMLDivElement | null) => {
      if (!el || !onPlace) return;
      const observer = new ResizeObserver(() => requestAnimationFrame(() => el.isConnected && onPlace(el.getBoundingClientRect())));
      observer.observe(el);
      return () => {
        observer.disconnect();
        onPlace(null);
      };
    },
    [onPlace],
  );
  if (!label) return children;
  return (
    <Tooltip.Root disableHoverablePopup onOpenChange={onOpenChange}>
      <Tooltip.Trigger render={children} />
      <Bubble side={side} popup={popup}>
        {label}
      </Bubble>
    </Tooltip.Root>
  );
}

/** A small mark that explains a setting when it is pointed at or focused; screen readers get the text as its description. */
export function InfoMark({ about, text }: { about: string; text: string }) {
  const id = useId();
  return (
    <>
      <Tooltip.Root>
        <Tooltip.Trigger
          delay={100}
          closeOnClick={false}
          aria-label={`About ${about}`}
          aria-describedby={id}
          className="inline-grid size-4.5 shrink-0 place-items-center rounded-xs text-ink-faint hover:text-ink focus-ring"
        >
          <Icon node={Info} size={13} />
        </Tooltip.Trigger>
        <Bubble side="top">{text}</Bubble>
      </Tooltip.Root>
      <span id={id} hidden>
        {text}
      </span>
    </>
  );
}
