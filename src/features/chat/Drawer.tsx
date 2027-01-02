import { Dialog } from "@base-ui/react/dialog";
import { X } from "lucide";
import { useRef, type ReactNode } from "react";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";

interface Props {
  title: string;
  left?: boolean;
  onClose: () => void;
  children: ReactNode;
}

/** A panel over the stage. It closes with Escape or a click beside it and gives the focus back. */
export function Drawer({ title, left, onClose, children }: Props) {
  const panel = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className={cn("drawer-scrim layer-dialog", left && "left")} />
        <Dialog.Popup ref={panel} data-dialog initialFocus={panel} className={cn("cv drawer layer-dialog", left && "left")}>
          <div className="drawer-head">
            <Dialog.Title render={<h3 className="truncate" />}>{title}</Dialog.Title>
            <Dialog.Close className="icon-btn" aria-label="Close panel">
              <Icon node={X} size={16} />
            </Dialog.Close>
          </div>
          <div className="drawer-body">{children}</div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
