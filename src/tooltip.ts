// Tooltips in the app's design (component .tooltip) instead of native title tooltips.
// Elements keep their title attribute in the markup. On first hover it moves to data-tip,
// so the browser shows no tooltip of its own. Embedded browsers are native windows above
// the HTML: if one lies below the element, the tooltip goes above instead.

const DELAY = 450;
const GAP = 6;
const MARGIN = 6;

let tip: HTMLDivElement | null = null;
let target: HTMLElement | null = null;
let timer = 0;
/** Where the pointer entered the target, to find it again after a re-render */
let pointer = { x: 0, y: 0 };

function tipFor(el: HTMLElement): string {
  const title = el.getAttribute("title");
  if (title !== null) {
    el.dataset.tip = title;
    el.removeAttribute("title");
    // Icon-only buttons would lose their accessible name together with the title
    if (!el.hasAttribute("aria-label") && !el.textContent?.trim()) el.setAttribute("aria-label", title);
  }
  return el.dataset.tip ?? "";
}

function tipTarget(node: EventTarget | null): HTMLElement | null {
  return node instanceof Element ? node.closest<HTMLElement>("[title], [data-tip]") : null;
}

function at(el: HTMLElement, p: { x: number; y: number }): boolean {
  const r = el.getBoundingClientRect();
  return p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom;
}

/** Would the tooltip below the element overlap an embedded browser? */
function overBrowser(r: DOMRect, y: number, t: DOMRect): boolean {
  const x0 = r.left + r.width / 2 - t.width / 2;
  return [...document.querySelectorAll(".b-surface")].some((s) => {
    const b = s.getBoundingClientRect();
    return b.width > 0 && x0 < b.right && x0 + t.width > b.left && y < b.bottom && y + t.height > b.top;
  });
}

function hide() {
  clearTimeout(timer);
  target = null;
  if (tip) {
    tip.remove();
    tip = null;
  }
}

function show(el: HTMLElement) {
  // Sidebar and tabs are re-rendered often (e.g. while Claude works): take the new element with the same text
  if (!el.isConnected) {
    const now = tipTarget(document.elementFromPoint(pointer.x, pointer.y));
    if (!now || tipFor(now) !== el.dataset.tip) return;
    el = target = now;
  }
  const text = tipFor(el);
  // While a menu is open only its own items get tooltips
  if (!text || (document.querySelector(".menu") && !el.closest(".menu"))) return;
  tip = document.createElement("div");
  tip.className = "tooltip";
  tip.setAttribute("role", "tooltip");
  tip.textContent = text;
  tip.style.visibility = "hidden";
  document.body.appendChild(tip);

  // Below the element, centered; above it if there is no room. Always inside the window.
  const r = el.getBoundingClientRect();
  const t = tip.getBoundingClientRect();
  let y = r.bottom + GAP;
  if (y + t.height > window.innerHeight - MARGIN || overBrowser(r, y, t)) y = r.top - GAP - t.height;
  const x = Math.min(Math.max(MARGIN, r.left + r.width / 2 - t.width / 2), window.innerWidth - t.width - MARGIN);
  tip.style.left = `${x}px`;
  tip.style.top = `${Math.max(MARGIN, y)}px`;
  tip.style.visibility = "";
}

export function initTooltips() {
  document.addEventListener("pointerover", (e) => {
    const el = tipTarget(e.target);
    if (el === target) return;
    // The same tooltip on a re-rendered element in the same spot: keep the running timer or the visible tooltip
    if (el && target && !target.isConnected && tipFor(el) === target.dataset.tip && at(el, pointer)) {
      target = el;
      return;
    }
    hide();
    if (!el) return;
    tipFor(el); // remove title right away, or the browser shows its own tooltip
    target = el;
    pointer = { x: e.clientX, y: e.clientY };
    timer = window.setTimeout(() => target && show(target), DELAY);
  });
  document.addEventListener("pointerdown", hide, true);
  document.addEventListener("keydown", hide, true);
  document.addEventListener("wheel", hide, { capture: true, passive: true });
  window.addEventListener("blur", hide);
  document.addEventListener("pointerleave", hide);
}
