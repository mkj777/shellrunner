const DELAY = 450;
const GAP = 6;
const MARGIN = 6;

let tip: HTMLDivElement | null = null;
let target: HTMLElement | null = null;
let timer = 0;
let pointer = { x: 0, y: 0 };

function tipFor(el: HTMLElement): string {
  const title = el.getAttribute("title");
  if (title !== null) {
    el.dataset.tip = title;
    el.removeAttribute("title");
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
  if (!el.isConnected) {
    const now = tipTarget(document.elementFromPoint(pointer.x, pointer.y));
    if (!now || tipFor(now) !== el.dataset.tip) return;
    el = target = now;
  }
  const text = tipFor(el);
  if (!text || (document.querySelector(".menu") && !el.closest(".menu"))) return;
  tip = document.createElement("div");
  tip.className = "tooltip";
  tip.setAttribute("role", "tooltip");
  tip.textContent = text;
  tip.style.visibility = "hidden";
  document.body.appendChild(tip);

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
    if (el && target && !target.isConnected && tipFor(el) === target.dataset.tip && at(el, pointer)) {
      target = el;
      return;
    }
    hide();
    if (!el) return;
    tipFor(el);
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
