// Alle Icons kommen aus Lucide (https://lucide.dev), hier nur als SVG-Strings aufbereitet.
import {
  ArrowLeft,
  ArrowRight,
  Bell,
  ChevronDown,
  CircleHelp,
  Columns2,
  Copy,
  ExternalLink,
  Folder,
  Globe,
  Minus,
  PanelLeft,
  Pin,
  Plus,
  RefreshCw,
  Rows2,
  Square,
  SquareTerminal,
  X,
  type IconNode,
} from "lucide";

interface Opts {
  size?: number;
  /** Strichstärke in echten Pixeln, unabhängig von der Größe (wie Lucides absoluteStrokeWidth) */
  stroke?: number;
  fill?: string;
  color?: string;
}

function svg(node: IconNode, { size = 16, stroke = 1.4, fill = "none", color = "currentColor" }: Opts = {}) {
  const sw = ((stroke * 24) / size).toFixed(3);
  const children = node
    .map(([tag, attrs]) => {
      const a = Object.entries(attrs)
        .map(([k, v]) => `${k}="${v}"`)
        .join(" ");
      return `<${tag} ${a}/>`;
    })
    .join("");
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="${fill}" stroke="${color}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round">${children}</svg>`;
}

export const icons = {
  sidebar: svg(PanelLeft),
  bell: svg(Bell),
  plus: svg(Plus),
  chevron: svg(ChevronDown, { size: 12, stroke: 1.3 }),
  back: svg(ArrowLeft),
  forward: svg(ArrowRight),
  folder: svg(Folder, { size: 17, stroke: 1.2, fill: "#4aa3f0", color: "#4aa3f0" }),
  close: svg(X, { size: 13, stroke: 1.3 }),
  terminal: svg(SquareTerminal),
  splitRight: svg(Columns2),
  splitDown: svg(Rows2),
  globe: svg(Globe),
  external: svg(ExternalLink, { size: 14 }),
  pin: svg(Pin, { size: 12, stroke: 1.2 }),
  help: svg(CircleHelp),
  refresh: svg(RefreshCw, { size: 13, stroke: 1.3 }),
  // Fenstersteuerung: 1 px Strich wie bei Windows 11
  winMin: svg(Minus, { size: 16, stroke: 1 }),
  winMax: svg(Square, { size: 14, stroke: 1 }),
  winRestore: svg(Copy, { size: 14, stroke: 1 }),
  winClose: svg(X, { size: 16, stroke: 1 }),
};
