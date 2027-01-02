import type { ReactNode } from "react";
import type { Shape } from "../../domain/chat";

const [EYE, SHADE, LIGHT] = ["#101113", "#0d0e10", "#fff"];

const FORMS: Record<Shape, (p: { color: string; eyes: string; alive: boolean }) => ReactNode> = {
  dome: ({ color, eyes, alive }) => (
    <>
      {alive && <circle className="main-beacon" cx="18" cy="4.4" r="4.8" fill={color} opacity=".32" />}
      <circle cx="18" cy="4.4" r="2.2" fill={color} />
      <path d="M18 8.2C10.5 8.2 6 13.4 6 20.6c0 4.8 1.9 9.2 5.4 10.6 2.1.8 4.4 1.1 6.6 1.1s4.5-.3 6.6-1.1C28.1 29.8 30 25.4 30 20.6 30 13.4 25.5 8.2 18 8.2Z" fill={color} />
      <path d="M18 9.2c-5.8 0-9.6 3.7-10.7 9.1 2.7-4.3 6.6-6.3 10.7-6.3s8 2 10.7 6.3C27.6 12.9 23.8 9.2 18 9.2Z" fill={LIGHT} opacity=".32" />
      <path d="M7.2 24.4c1.2 3.4 3 5.7 5.5 6.5 1.8.6 3.5.8 5.3.8s3.5-.2 5.3-.8c2.5-.8 4.3-3.1 5.5-6.5-2.6 2.5-6.3 3.9-10.8 3.9s-8.2-1.4-10.8-3.9Z" fill={SHADE} opacity=".2" />
      <g className={eyes}>
      <rect x="12.4" y="17" width="3.3" height="5.2" rx="1.65" fill={EYE} />
      <rect x="20.3" y="17" width="3.3" height="5.2" rx="1.65" fill={EYE} />
      <circle cx="13.5" cy="18.6" r=".85" fill={LIGHT} opacity=".88" />
      <circle cx="21.4" cy="18.6" r=".85" fill={LIGHT} opacity=".88" />
      </g>
    </>
  ),
  cuboid: ({ color, eyes }) => (
    <>
      <rect x="10.2" y="5.2" width="5.2" height="3.6" rx="1.8" fill={color} />
      <rect x="20.6" y="5.2" width="5.2" height="3.6" rx="1.8" fill={color} />
      <rect x="5.5" y="7.5" width="25" height="23.5" rx="7.5" fill={color} />
      <path d="M13 8.5h10c3.6 0 6.2 2.4 6.5 6.1-2.6-2.4-6.4-3.7-11.5-3.7S9.1 12.2 6.5 14.6C6.8 10.9 9.4 8.5 13 8.5Z" fill={LIGHT} opacity=".28" />
      <path d="M6.3 23.6c.7 4 3.3 6.5 7 6.5h9.4c3.7 0 6.3-2.5 7-6.5-2.7 2.5-6.6 3.7-11.7 3.7s-9-1.2-11.7-3.7Z" fill={SHADE} opacity=".18" />
      <g className={eyes}>
      <rect x="11.6" y="16" width="3.6" height="5" rx="1.4" fill={EYE} />
      <rect x="20.8" y="16" width="3.6" height="5" rx="1.4" fill={EYE} />
      <circle cx="12.7" cy="17.5" r=".8" fill={LIGHT} opacity=".84" />
      <circle cx="21.9" cy="17.5" r=".8" fill={LIGHT} opacity=".84" />
      </g>
    </>
  ),
  clover: ({ color, eyes }) => (
    <>
      <path d="M18 4.8c3.6 0 6.1 2.2 6.8 5.2 3.3.3 6.4 3 6.4 7.1 0 3.2-1.9 5.5-4.1 6.7-.1 4.4-3.7 7.6-9.1 7.6s-9-3.2-9.1-7.6C6.7 22.6 4.8 20.3 4.8 17.1c0-4.1 3.1-6.8 6.4-7.1.7-3 3.2-5.2 6.8-5.2Z" fill={color} />
      <path d="M18 5.9c-2.8 0-4.8 1.6-5.6 4.2 1.8-.9 3.7-1.4 5.6-1.4s3.8.5 5.6 1.4c-.8-2.6-2.8-4.2-5.6-4.2Z" fill={LIGHT} opacity=".28" />
      <path d="M9.7 23.6c.5 4.2 3.6 6.8 8.3 6.8s7.8-2.6 8.3-6.8c-2.3 2.1-5.1 3.2-8.3 3.2s-6-1.1-8.3-3.2Z" fill={SHADE} opacity=".17" />
      <g className={eyes}>
      <circle cx="13.8" cy="18.2" r="2.1" fill={EYE} />
      <circle cx="22.2" cy="18.2" r="2.1" fill={EYE} />
      <circle cx="13.1" cy="17.4" r=".75" fill={LIGHT} opacity=".85" />
      <circle cx="21.5" cy="17.4" r=".75" fill={LIGHT} opacity=".85" />
      </g>
    </>
  ),
  capsule: ({ color, eyes }) => (
    <>
      <rect x="17" y="4.2" width="2" height="5.4" rx="1" fill={color} />
      <circle cx="18" cy="4" r="2.2" fill={color} />
      <rect x="8.2" y="8.4" width="19.6" height="23.4" rx="9.8" fill={color} />
      <path d="M18 9.3c-4.7 0-8.1 3.1-8.8 7.5 2.4-3.1 5.3-4.6 8.8-4.6s6.4 1.5 8.8 4.6c-.7-4.4-4.1-7.5-8.8-7.5Z" fill={LIGHT} opacity=".28" />
      <path d="M9.1 23.5c1.1 4.5 4.5 7.4 8.9 7.4s7.8-2.9 8.9-7.4c-2.3 2.4-5.3 3.7-8.9 3.7s-6.6-1.3-8.9-3.7Z" fill={SHADE} opacity=".18" />
      <g className={eyes}>
      <rect x="12.2" y="16.8" width="4.2" height="3.2" rx="1.6" fill={EYE} />
      <rect x="19.6" y="16.8" width="4.2" height="3.2" rx="1.6" fill={EYE} />
      <circle cx="13.4" cy="17.9" r=".7" fill={LIGHT} opacity=".85" />
      <circle cx="20.8" cy="17.9" r=".7" fill={LIGHT} opacity=".85" />
      </g>
    </>
  ),
  droplet: ({ color, eyes }) => (
    <>
      <path d="M18 4.4C24.4 9.6 29.8 15 29.8 21.4c0 6.2-5 10.4-11.8 10.4S6.2 27.6 6.2 21.4C6.2 15 11.6 9.6 18 4.4Z" fill={color} />
      <path d="M18 5.8c-4.5 3.8-8.7 8-10.3 12.8 2.8-3.7 6.3-5.8 10.3-5.8s7.5 2.1 10.3 5.8C26.7 13.8 22.5 9.6 18 5.8Z" fill={LIGHT} opacity=".26" />
      <path d="M7.3 23.8c1.5 4.4 5.5 7.1 10.7 7.1s9.2-2.7 10.7-7.1c-2.7 2.4-6.3 3.7-10.7 3.7s-8-1.3-10.7-3.7Z" fill={SHADE} opacity=".18" />
      <g className={eyes}>
      <rect x="12.8" y="18.2" width="3" height="4.8" rx="1.5" fill={EYE} />
      <rect x="20.2" y="18.2" width="3" height="4.8" rx="1.5" fill={EYE} />
      <circle cx="13.8" cy="19.6" r=".75" fill={LIGHT} opacity=".84" />
      <circle cx="21.2" cy="19.6" r=".75" fill={LIGHT} opacity=".84" />
      </g>
    </>
  ),
  ears: ({ color, eyes }) => (
    <>
      <path d="M7.6 14.5 9.8 6.4c.4-1.3 1.9-1.6 2.9-.7l4.2 3.8h2.2l4.2-3.8c1-.9 2.5-.6 2.9.7l2.2 8.1c1.3 2 2 4.3 2 6.8 0 6.1-4.8 10.3-12.4 10.3S5.6 27.4 5.6 21.3c0-2.5.7-4.8 2-6.8Z" fill={color} />
      <path d="M10.4 7.8 9.2 13.2c2.5-1.9 5.5-2.8 8.8-2.8s6.3.9 8.8 2.8l-1.2-5.4-3.7 3.3c-.7.6-1.6.9-2.5.9h-2.8c-.9 0-1.8-.3-2.5-.9l-3.7-3.3Z" fill={LIGHT} opacity=".24" />
      <path d="M6.8 23.8c1.5 4.3 5.4 6.9 11.2 6.9s9.7-2.6 11.2-6.9c-2.7 2.4-6.4 3.7-11.2 3.7s-8.5-1.3-11.2-3.7Z" fill={SHADE} opacity=".18" />
      <g className={eyes}>
      <ellipse cx="13.6" cy="19.8" rx="1.8" ry="2.5" fill={EYE} />
      <ellipse cx="22.4" cy="19.8" rx="1.8" ry="2.5" fill={EYE} />
      <circle cx="13" cy="18.9" r=".7" fill={LIGHT} opacity=".84" />
      <circle cx="21.8" cy="18.9" r=".7" fill={LIGHT} opacity=".84" />
      </g>
    </>
  ),
};

interface Props {
  shape: Shape;
  color: string;
  size?: number;
  /** Whether its light glows, as it does on the main companion. */
  alive?: boolean;
}

/** The figure of a companion; it breathes and blinks unless it is tiny. */
export function Figure({ shape, color, size = 26, alive = false }: Props) {
  const moves = size >= 18;
  const Form = FORMS[shape] ?? FORMS.dome;
  return (
    <svg className={moves ? `comp-svg comp-${shape}` : "comp-svg"} width={size} height={size} viewBox="0 0 36 36" fill="none" aria-hidden="true">
      <g className={moves ? "comp-body" : undefined}>{Form({ color, eyes: moves ? "comp-eyes" : "", alive })}</g>
    </svg>
  );
}
