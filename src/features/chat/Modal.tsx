import { Dialog } from "@base-ui/react/dialog";
import type { ReactNode, RefObject } from "react";
import { cn } from "../../ui/cn";

interface Props {
  label: string;
  onClose: () => void;
  initialFocus?: RefObject<HTMLElement | null>;
  className?: string;
  children: ReactNode;
}

/** A dialog of the chat view; its heading stands in its content. */
export function Modal({ label, onClose, initialFocus, className, children }: Props) {
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="chat-scrim layer-dialog" />
        <Dialog.Popup data-dialog aria-label={label} initialFocus={initialFocus} className={cn("cv chat-modal layer-dialog", className)}>
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
