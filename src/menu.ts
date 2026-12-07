// Context menu in the app's design (component .menu in styles/components.css).
// Embedded browsers are native windows and would sit on top: while the menu is open,
// the browsers it covers are hidden.

import { setOccluder } from "./browser";

export type MenuEntry =
  | {
      text: string;
      action: () => void;
      icon?: string;
      hint?: string;
      enabled?: boolean;
      danger?: boolean;
      /** The current value in a select field: highlighted instead of a check mark */
      selected?: boolean;
      /** Tooltip on hover */
      tip?: string;
    }
  | "-";

let current: { el: HTMLElement; close: () => void } | null = null;

export function closeMenu() {
  current?.close();
}

export function menuOpen(): boolean {
  return current !== null;
}

/** width: menu at least as wide as its trigger (select fields); wider options grow it to the left */
export function openMenu(items: MenuEntry[], at: { x: number; y: number; width?: number }) {
  closeMenu();
  const el = document.createElement("div");
  el.className = "menu";
  if (at.width) el.style.minWidth = `${at.width}px`;
  el.tabIndex = -1;
  el.setAttribute("role", "menu");

  const buttons: HTMLButtonElement[] = [];
  // Lists without icons (select fields) get no empty icon column
  const anyIcon = items.some((i) => i !== "-" && i.icon);
  for (const item of items) {
    if (item === "-") {
      if (el.lastElementChild && !el.lastElementChild.classList.contains("menu-sep")) {
        el.insertAdjacentHTML("beforeend", `<div class="menu-sep" role="separator"></div>`);
      }
      continue;
    }
    const b = document.createElement("button");
    b.className = `menu-item${item.danger ? " danger" : ""}${item.selected ? " selected" : ""}`;
    b.setAttribute("role", "menuitem");
    b.disabled = item.enabled === false;
    if (item.tip) b.title = item.tip;
    b.innerHTML = `${anyIcon ? `<span class="menu-icon">${item.icon ?? ""}</span>` : ""}<span class="menu-label"></span>${
      item.hint ? `<span class="menu-hint"></span>` : ""
    }`;
    b.querySelector(".menu-label")!.textContent = item.text;
    if (item.hint) b.querySelector(".menu-hint")!.textContent = item.hint;
    b.addEventListener("click", () => {
      close();
      item.action();
    });
    b.addEventListener("pointermove", () => setActive(buttons.indexOf(b)));
    buttons.push(b);
    el.appendChild(b);
  }
  if (el.lastElementChild?.classList.contains("menu-sep")) el.lastElementChild.remove();

  let active = -1;
  const setActive = (i: number) => {
    active = i;
    buttons.forEach((b, j) => b.classList.toggle("active", j === i));
  };
  const move = (d: number) => {
    const enabled = buttons.map((b, i) => (b.disabled ? -1 : i)).filter((i) => i >= 0);
    if (!enabled.length) return;
    const pos = enabled.indexOf(active);
    setActive(enabled[(pos + d + enabled.length) % enabled.length] ?? enabled[0]);
  };

  const previousFocus = document.activeElement as HTMLElement | null;
  const onKey = (e: KeyboardEvent) => {
    e.stopPropagation();
    if (e.key === "ArrowDown") move(1);
    else if (e.key === "ArrowUp") move(-1);
    else if (e.key === "Enter" || e.key === " ") buttons[active]?.click();
    else if (e.key === "Escape" || e.key === "Tab") close(true);
    else return;
    e.preventDefault();
  };
  const onOutside = (e: PointerEvent) => {
    if (!el.contains(e.target as Node)) close();
  };
  const onBlur = () => close();

  function close(restoreFocus = false) {
    if (current?.el !== el) return;
    current = null;
    el.remove();
    setOccluder(null);
    document.removeEventListener("pointerdown", onOutside, true);
    window.removeEventListener("blur", onBlur);
    window.removeEventListener("resize", onBlur);
    if (restoreFocus) previousFocus?.focus();
  }

  el.addEventListener("keydown", onKey);
  el.addEventListener("contextmenu", (e) => e.preventDefault());
  document.addEventListener("pointerdown", onOutside, true);
  window.addEventListener("blur", onBlur);
  window.addEventListener("resize", onBlur);

  // Attach invisibly, measure, then keep it inside the window
  el.style.visibility = "hidden";
  document.body.appendChild(el);
  // Layout size, not getBoundingClientRect: the opening animation scales the menu, which would
  // measure it too small and shift it once the animation ends
  const width = el.offsetWidth;
  const height = el.offsetHeight;
  const margin = 6;
  // A menu wider than its trigger keeps its right edge under the trigger's right edge
  const left = at.width && width > at.width ? at.x + at.width - width : at.x;
  const x = Math.min(left, window.innerWidth - width - margin);
  const y = at.y + height > window.innerHeight - margin ? Math.max(margin, at.y - height) : at.y;
  el.style.left = `${Math.max(margin, x)}px`;
  el.style.top = `${y}px`;
  el.style.visibility = "";
  current = { el, close };
  setOccluder(el.getBoundingClientRect());
  el.focus();
}
