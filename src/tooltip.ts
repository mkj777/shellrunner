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

function tipFor(el: HTMLElement): string {
  const title = el.getAttribute("title");
  if (title !== null) {
    el.dataset.tip = title;
    el.removeAttribute("title");
  }
  return el.dataset.tip ?? "";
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
  const text = tipFor(el);
  if (!text || !el.isConnected || document.querySelector(".menu")) return;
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
    const el = (e.target as HTMLElement).closest<HTMLElement>("[title], [data-tip]");
    if (el === target) return;
    hide();
    if (!el) return;
    tipFor(el); // remove title right away, or the browser shows its own tooltip
    target = el;
    timer = window.setTimeout(() => target === el && show(el), DELAY);
  });
  document.addEventListener("pointerdown", hide, true);
  document.addEventListener("keydown", hide, true);
  document.addEventListener("wheel", hide, { capture: true, passive: true });
  window.addEventListener("blur", hide);
  document.addEventListener("pointerleave", hide);
}
