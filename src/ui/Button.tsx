import { Button as Base } from "@base-ui/react/button";
import type { IconNode } from "lucide";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";
import { Icon } from "./Icon";
import { Tip } from "./Tooltip";

const VARIANTS = {
  primary: "bg-accent text-accent-ink font-semibold hover:bg-accent-hover",
  secondary: "border border-line-strong text-ink hover:bg-hover hover:border-line-hover",
  quiet: "text-ink-muted hover:bg-hover hover:text-ink",
};

const SIZES = { md: "h-control px-3 text-base", sm: "h-control-sm px-2 text-sm" };

type Props = Omit<ComponentProps<typeof Base>, "className"> & { variant?: keyof typeof VARIANTS; size?: keyof typeof SIZES; className?: string };

export function Button({ variant = "secondary", size = "md", className, ...props }: Props) {
  return (
    <Base
      {...props}
      className={cn("inline-flex shrink-0 items-center justify-center gap-1.5 rounded-sm focus-ring disabled:pointer-events-none disabled:opacity-45", VARIANTS[variant], SIZES[size], className)}
    />
  );
}

type IconButtonProps = Omit<ComponentProps<typeof Base>, "children" | "className"> & {
  label: string;
  icon?: IconNode;
  iconSize?: number;
  size?: "xs" | "sm" | "md";
  tip?: boolean;
  tipSide?: "top" | "bottom";
  className?: string;
  children?: ReactNode;
};

const ICON_SIZES = { xs: "size-4.5 rounded-xs", sm: "size-control-sm rounded-sm", md: "size-control rounded-sm" };

/** A button that is only its icon; `label` is its name and its tooltip. */
export function IconButton({ label, icon, iconSize, size = "md", tip = true, tipSide, className, children, ...props }: IconButtonProps) {
  const button = (
    <Base
      aria-label={label}
      {...props}
      className={cn("inline-grid shrink-0 place-items-center text-ink-secondary hover:bg-hover hover:text-ink focus-ring disabled:text-ink-faint", ICON_SIZES[size], className)}
    >
      {icon ? <Icon node={icon} size={iconSize ?? (size === "md" ? 16 : size === "sm" ? 14 : 13)} /> : children}
    </Base>
  );
  return tip ? (
    <Tip label={label} side={tipSide}>
      {button}
    </Tip>
  ) : (
    button
  );
}
