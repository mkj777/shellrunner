// All icons come from Lucide (https://lucide.dev), only turned into SVG strings here.
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ClipboardPaste,
  Eraser,
  FolderOpen,
  MessageSquare,
  Pencil,
  PinOff,
  TextSelect,
  TriangleAlert,
  ChevronDown,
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
  Settings,
  Square,
  SquareTerminal,
  X,
  type IconNode,
} from "lucide";

interface Opts {
  size?: number;
  /** Stroke width in real pixels, independent of size (like Lucide's absoluteStrokeWidth) */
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
  plus: svg(Plus),
  chevron: svg(ChevronDown, { size: 12, stroke: 1.3 }),
  chevronDown: svg(ChevronDown, { size: 14 }),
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
  settings: svg(Settings),
  refresh: svg(RefreshCw, { size: 13, stroke: 1.3 }),
  message: svg(MessageSquare, { size: 14, stroke: 1.4 }),
  // Context menu
  copy: svg(Copy, { size: 15 }),
  paste: svg(ClipboardPaste, { size: 15 }),
  selectAll: svg(TextSelect, { size: 15 }),
  eraser: svg(Eraser, { size: 15 }),
  pencil: svg(Pencil, { size: 15 }),
  pinMenu: svg(Pin, { size: 15 }),
  pinOff: svg(PinOff, { size: 15 }),
  folderOpen: svg(FolderOpen, { size: 15 }),
  check: svg(Check, { size: 15 }),
  /** Choice that works but is not recommended (colored via .warn-mark) */
  warn: svg(TriangleAlert, { size: 14, stroke: 1.4 }),
  splitRightMenu: svg(Columns2, { size: 15 }),
  splitDownMenu: svg(Rows2, { size: 15 }),
  globeMenu: svg(Globe, { size: 15 }),
  plusMenu: svg(Plus, { size: 15 }),
  terminalMenu: svg(SquareTerminal, { size: 15 }),
  closeMenu: svg(X, { size: 15 }),
  // Window controls: 1 px stroke like Windows 11
  winMin: svg(Minus, { size: 16, stroke: 1 }),
  winMax: svg(Square, { size: 14, stroke: 1 }),
  winRestore: svg(Copy, { size: 14, stroke: 1 }),
  winClose: svg(X, { size: 16, stroke: 1 }),
};
