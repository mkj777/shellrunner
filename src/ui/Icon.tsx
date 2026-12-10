import type { IconNode } from "lucide";
import { createElement } from "react";

/** A Lucide icon; the stroke is given in real pixels so small icons stay sharp. */
export function Icon({ node, size = 16, stroke = 1.4, className }: { node: IconNode; size?: number; stroke?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={(stroke * 24) / size}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden
    >
      {node.map(([tag, attrs], i) => createElement(tag, { key: i, ...attrs }))}
    </svg>
  );
}
