import { Tooltip } from "@base-ui/react/tooltip";
import type { ReactElement, ReactNode } from "react";

export const TooltipProvider = ({ children }: { children: ReactNode }) => <Tooltip.Provider delay={450}>{children}</Tooltip.Provider>;

/** Names what an element does, in the app's own style instead of the system's. */
export function Tip({ label, side = "bottom", children }: { label?: ReactNode; side?: "top" | "bottom" | "right"; children: ReactElement<Record<string, unknown>> }) {
  if (!label) return children;
  return (
    <Tooltip.Root disableHoverablePopup>
      <Tooltip.Trigger render={children} />
      <Tooltip.Portal>
        <Tooltip.Positioner side={side} sideOffset={6} collisionPadding={6} className="layer-tooltip">
          <Tooltip.Popup className="max-w-70 rounded-sm border border-line-strong bg-overlay px-2 py-1 text-sm text-ink shadow-overlay">{label}</Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
