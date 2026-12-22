import { Tooltip } from "@base-ui/react/tooltip";
import { Info } from "lucide";
import { type ReactElement, type ReactNode, useId } from "react";
import { Icon } from "./Icon";

export const TooltipProvider = ({ children }: { children: ReactNode }) => <Tooltip.Provider delay={450}>{children}</Tooltip.Provider>;

const Bubble = ({ side, children }: { side: "top" | "bottom" | "right"; children: ReactNode }) => (
  <Tooltip.Portal>
    <Tooltip.Positioner side={side} sideOffset={6} collisionPadding={6} className="layer-tooltip">
      <Tooltip.Popup className="max-w-70 rounded-sm border border-line-strong bg-overlay px-2 py-1 text-sm text-ink shadow-overlay">{children}</Tooltip.Popup>
    </Tooltip.Positioner>
  </Tooltip.Portal>
);

/** Names what an element does, in the app's own style instead of the system's. */
export function Tip({ label, side = "bottom", children }: { label?: ReactNode; side?: "top" | "bottom" | "right"; children: ReactElement<Record<string, unknown>> }) {
  if (!label) return children;
  return (
    <Tooltip.Root disableHoverablePopup>
      <Tooltip.Trigger render={children} />
      <Bubble side={side}>{label}</Bubble>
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
