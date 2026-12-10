import { Input } from "@base-ui/react/input";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";

type Props = Omit<ComponentProps<typeof Input>, "className"> & { className?: string; trailing?: ReactNode };

/** A text field, optionally with a button inside its frame. */
export function TextField({ className, trailing, ...props }: Props) {
  return (
    <span className={cn("flex h-control min-w-0 items-center overflow-hidden rounded-sm border border-line-strong bg-field focus-within:border-accent", className)}>
      <Input spellCheck={false} {...props} className="h-full min-w-0 flex-1 border-0 bg-transparent px-2.5 text-ink outline-none placeholder:text-ink-faint" />
      {trailing}
    </span>
  );
}
