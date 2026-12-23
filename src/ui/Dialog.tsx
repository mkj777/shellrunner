import { Dialog as Base } from "@base-ui/react/dialog";
import { X } from "lucide";
import type { ReactNode, RefObject } from "react";
import { IconButton } from "./Button";
import { cn } from "./cn";

interface Props {
  title: string;
  onClose: () => void;
  initialFocus?: RefObject<HTMLElement | null>;
  className?: string;
  children: ReactNode;
}

export function Dialog({ title, onClose, initialFocus, className, children }: Props) {
  return (
    <Base.Root open onOpenChange={(open) => !open && onClose()}>
      <Base.Portal>
        <Base.Backdrop className="fixed inset-0 layer-dialog bg-scrim" />
        <Base.Popup
          data-dialog
          initialFocus={initialFocus}
          finalFocus={false}
          className={cn(
            "fixed top-1/2 left-1/2 layer-dialog flex max-h-[calc(100vh-4rem)] w-105 max-w-[calc(100vw-2rem)] -translate-1/2 flex-col rounded-md border border-line-strong bg-chrome shadow-overlay outline-none",
            className,
          )}
        >
          <header className="flex shrink-0 items-center justify-between border-b border-line py-2 pr-2 pl-5">
            <Base.Title className="m-0 text-title font-semibold">{title}</Base.Title>
            <IconButton label="Close" icon={X} size="sm" tip={false} onClick={onClose} />
          </header>
          {children}
        </Base.Popup>
      </Base.Portal>
    </Base.Root>
  );
}

export const DialogBody = ({ children }: { children: ReactNode }) => <div className="min-h-0 overflow-y-auto px-5 py-4 scroll-thin">{children}</div>;

/** The buttons of a dialog, equally wide; together they fill its width. */
export const DialogActions = ({ children }: { children: ReactNode }) => <div className="grid shrink-0 auto-cols-fr grid-flow-col gap-2 px-5 pt-1 pb-5">{children}</div>;
