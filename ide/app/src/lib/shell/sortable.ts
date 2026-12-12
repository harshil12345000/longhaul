// Drag to reorder and keyboard reorder for a list. No library: pointer events, so mouse, pen, trackpad
// and touch all work. Used by the sidebar (projects, chats), the right panel tabs and Settings, General, Layout.
//
//   <ul use:sortable={{ axis: "y", onmove: (id, to, shown) => ..., label: (id) => name }}>
//     <li data-dnd-id={id} data-dnd-group="pinned"> <span data-dnd-handle data-testid="drag-handle"></span> ... </li>
//
// - A row is any element with `data-dnd-id`. Rows move only among rows of the same `data-dnd-group`.
// - Mouse and pen: press on the row or its handle and move 4 px. Touch: press on the handle (the row scrolls).
// - While dragging: a ghost of the row follows the pointer, the row itself dims, a 2 px accent line
//   (`data-testid="drop-indicator"`) shows the slot between rows, and the nearest scroll area scrolls at its edges.
//   Esc cancels. A drag that moved does not also click the row.
// - Keyboard: Alt+Up / Alt+Down (Alt+Left / Alt+Right on a horizontal list) on a focused row moves it one place.
// - Every move is announced to screen readers: "Moved Preview to position 2 of 5".

import { dropSlot, movedWords, step } from "../state/layout.logic";

export interface SortableOptions {
  axis?: "x" | "y";
  /** Called once per finished move: the row id, its new index among `shown` (its group's ids before the move). */
  onmove: (id: string, to: number, shown: string[]) => void;
  /** The name a screen reader hears. */
  label?: (id: string) => string;
  disabled?: boolean;
}

const THRESHOLD = 4;
const EDGE = 36;

let live: HTMLElement | null = null;
/** Speaks `text` through one shared polite live region. */
export function announce(text: string): void {
  if (!live || !live.isConnected) {
    live = document.createElement("div");
    live.setAttribute("aria-live", "polite");
    live.setAttribute("role", "status");
    live.setAttribute("data-testid", "reorder-announce");
    live.className = "sr-only";
    Object.assign(live.style, { position: "fixed", width: "1px", height: "1px", overflow: "hidden", clip: "rect(0 0 0 0)", whiteSpace: "nowrap", left: "0", top: "0" });
    document.body.appendChild(live);
  }
  live.textContent = "";
  const el = live;
  requestAnimationFrame(() => (el.textContent = text));
}

let styled = false;
/** The few global rules a drag needs: no text selection, a grabbing cursor, the dragged row dimmed. */
function ensureStyle(): void {
  if (styled) return;
  styled = true;
  const st = document.createElement("style");
  st.textContent = ".dnd-active, .dnd-active * { user-select: none !important; -webkit-user-select: none !important; cursor: grabbing !important; } .dnd-source { opacity: 0.35; } .dnd-ghost { display: flex; align-items: center; }";
  document.head.appendChild(st);
}

function scrollParent(el: HTMLElement | null, axis: "x" | "y"): HTMLElement | null {
  for (let n = el?.parentElement ?? null; n; n = n.parentElement) {
    const s = getComputedStyle(n);
    const o = axis === "y" ? s.overflowY : s.overflowX;
    if ((o === "auto" || o === "scroll") && (axis === "y" ? n.scrollHeight > n.clientHeight : n.scrollWidth > n.clientWidth)) return n;
  }
  return null;
}

export function sortable(node: HTMLElement, opts: SortableOptions) {
  let o = opts;
  const axis = () => o.axis ?? "y";
  node.dataset.dndRoot = "";
  /** A row of this list, not of a list nested inside it (chats inside a project). */
  const mine = (r: HTMLElement) => r.parentElement?.closest("[data-dnd-root]") === node;
  const rowsOf = (group: string | null) =>
    [...node.querySelectorAll<HTMLElement>("[data-dnd-id]")].filter((r) => mine(r) && r.dataset.dndGroup === (group ?? undefined) && r.offsetParent !== null);
  const idsOf = (rows: HTMLElement[]) => rows.map((r) => r.dataset.dndId!);
  const name = (id: string) => o.label?.(id) ?? id;

  function finish(id: string, to: number, shown: string[]) {
    o.onmove(id, to, shown);
    announce(movedWords(name(id), to, shown.length));
  }

  // ------------------------------------------------------------------------------------------ keyboard
  function onkey(e: KeyboardEvent) {
    if (o.disabled || !e.altKey || e.ctrlKey || e.metaKey) return;
    const back = axis() === "y" ? "ArrowUp" : "ArrowLeft";
    const fwd = axis() === "y" ? "ArrowDown" : "ArrowRight";
    if (e.key !== back && e.key !== fwd) return;
    const row = (e.target as HTMLElement).closest<HTMLElement>("[data-dnd-id]");
    if (!row || !mine(row)) return;
    e.preventDefault();
    e.stopPropagation();
    const shown = idsOf(rowsOf(row.dataset.dndGroup ?? null));
    const id = row.dataset.dndId!;
    const to = step(shown, id, e.key === back ? -1 : 1);
    if (to === null) return announce(`${name(id)} is already ${e.key === back ? "first" : "last"}`);
    finish(id, to, shown);
    // Keep focus on the moved row once the list has re-rendered.
    const was = document.activeElement as HTMLElement | null;
    const refocus = () => {
      // The list may have been drawn again, so look in the page when this node is gone.
      const again = (node.isConnected ? node : document).querySelector<HTMLElement>(`[data-dnd-id="${CSS.escape(id)}"]`);
      if (!again) return;
      const pick = 'button:not([tabindex="-1"]), [tabindex="0"]';
      const f = was && again.contains(was) ? was : again.matches(pick) ? again : again.querySelector<HTMLElement>(pick);
      if (f && document.activeElement !== f) f.focus();
    };
    // A focused row that is moved loses focus at the next frame (the browser's focus fix up), so focus it after.
    requestAnimationFrame(() => setTimeout(refocus, 0));
  }

  // ------------------------------------------------------------------------------------------ pointer
  let drag: {
    pointerId: number; id: string; row: HTMLElement; group: string | null; x0: number; y0: number; started: boolean;
    ghost?: HTMLElement; line?: HTMLElement; dx: number; dy: number; to: number; shown: string[]; scroller: HTMLElement | null; raf: number; x: number; y: number;
  } | null = null;

  function down(e: PointerEvent) {
    if (o.disabled || drag || e.button !== 0) return;
    const t = e.target as HTMLElement;
    const row = t.closest<HTMLElement>("[data-dnd-id]");
    if (!row || !mine(row)) return;
    const onHandle = !!t.closest("[data-dnd-handle]");
    if (e.pointerType === "touch" && !onHandle) return;
    // Text fields and menus inside a row keep their own pointer behaviour.
    if (t.closest("input, textarea, [data-dnd-ignore]")) return;
    if (onHandle) e.preventDefault();
    drag = { pointerId: e.pointerId, id: row.dataset.dndId!, row, group: row.dataset.dndGroup ?? null, x0: e.clientX, y0: e.clientY, started: false, dx: 0, dy: 0, to: -1, shown: [], scroller: null, raf: 0, x: e.clientX, y: e.clientY };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", cancel, true);
    window.addEventListener("keydown", esc, true);
  }

  function start() {
    if (!drag) return;
    const d = drag;
    const r = d.row.getBoundingClientRect();
    d.started = true;
    d.dx = d.x0 - r.left;
    d.dy = d.y0 - r.top;
    d.shown = idsOf(rowsOf(d.group));
    d.to = d.shown.indexOf(d.id);
    d.scroller = scrollParent(node, axis());
    ensureStyle();
    // A row that holds more than itself (a project and its chats) names the part to show with `data-dnd-ghost`.
    const src = d.row.querySelector<HTMLElement>("[data-dnd-ghost]") ?? d.row;
    const g = src.getBoundingClientRect();
    const ghost = src.cloneNode(true) as HTMLElement;
    ghost.removeAttribute("data-dnd-id");
    ghost.querySelectorAll("[data-testid]").forEach((n) => n.removeAttribute("data-testid"));
    ghost.setAttribute("aria-hidden", "true");
    ghost.className += " dnd-ghost";
    // The copy lives outside the list, so styles that depend on its parents are copied by hand.
    const cs = getComputedStyle(src);
    for (const k of ["fontFamily", "fontSize", "fontWeight", "lineHeight", "letterSpacing", "color", "padding", "display", "alignItems", "justifyContent", "gap", "whiteSpace", "border"] as const) ghost.style[k] = cs[k];
    Object.assign(ghost.style, {
      position: "fixed", left: `${g.left}px`, top: `${g.top}px`, width: `${g.width}px`, height: `${g.height}px`, margin: "0", zIndex: "1000",
      pointerEvents: "none", opacity: "1", background: "var(--bg-3)", borderRadius: "var(--radius-sm)", boxShadow: "var(--shadow-overlay, 0 6px 20px rgb(0 0 0 / 0.3))",
      listStyle: "none", boxSizing: "border-box", overflow: "hidden",
    });
    document.body.appendChild(ghost);
    d.ghost = ghost;
    const line = document.createElement("div");
    line.setAttribute("data-testid", "drop-indicator");
    line.setAttribute("aria-hidden", "true");
    Object.assign(line.style, { position: "fixed", zIndex: "1001", pointerEvents: "none", background: "var(--accent)", borderRadius: "1px" });
    document.body.appendChild(line);
    d.line = line;
    d.row.classList.add("dnd-source");
    document.documentElement.classList.add("dnd-active");
    tick();
  }

  function place() {
    if (!drag?.started) return;
    const d = drag;
    const y = axis() === "y";
    d.ghost!.style.transform = y ? `translate(0, ${d.y - d.y0}px)` : `translate(${d.x - d.x0}px, 0)`;
    const rows = rowsOf(d.group);
    if (!rows.length) return;
    const rects = rows.map((r) => r.getBoundingClientRect());
    const mids = rects.map((b) => (y ? b.top + b.height / 2 : b.left + b.width / 2));
    const from = rows.indexOf(d.row);
    const { slot, to } = dropSlot(mids, y ? d.y : d.x, from);
    d.to = to;
    const line = d.line!;
    const same = to === from;
    line.style.display = same ? "none" : "block";
    if (same) return;
    if (y) {
      const at = slot < rects.length ? rects[slot].top : rects[rects.length - 1].bottom;
      const ref = rects[Math.min(slot, rects.length - 1)];
      Object.assign(line.style, { left: `${ref.left + 4}px`, width: `${Math.max(12, ref.width - 8)}px`, top: `${Math.round(at - 1)}px`, height: "2px" });
    } else {
      const at = slot < rects.length ? rects[slot].left : rects[rects.length - 1].right;
      const ref = rects[Math.min(slot, rects.length - 1)];
      Object.assign(line.style, { top: `${ref.top + 3}px`, height: `${Math.max(12, ref.height - 6)}px`, left: `${Math.round(at - 1)}px`, width: "2px" });
    }
  }

  /** Scrolls the nearest scroll area while the pointer is near its edge. */
  function tick() {
    if (!drag?.started) return;
    const d = drag;
    const s = d.scroller;
    if (s) {
      const b = s.getBoundingClientRect();
      const p = axis() === "y" ? d.y : d.x;
      const lo = axis() === "y" ? b.top : b.left;
      const hi = axis() === "y" ? b.bottom : b.right;
      const v = p < lo + EDGE ? -Math.ceil((lo + EDGE - p) / 4) : p > hi - EDGE ? Math.ceil((p - (hi - EDGE)) / 4) : 0;
      if (v) {
        if (axis() === "y") s.scrollTop += v;
        else s.scrollLeft += v;
        place();
      }
    }
    d.raf = requestAnimationFrame(tick);
  }

  function move(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.pointerId) return;
    drag.x = e.clientX;
    drag.y = e.clientY;
    if (!drag.started) {
      if (Math.hypot(e.clientX - drag.x0, e.clientY - drag.y0) < THRESHOLD) return;
      start();
    }
    e.preventDefault();
    place();
  }

  function cleanup() {
    window.removeEventListener("pointermove", move, true);
    window.removeEventListener("pointerup", up, true);
    window.removeEventListener("pointercancel", cancel, true);
    window.removeEventListener("keydown", esc, true);
    if (!drag) return;
    cancelAnimationFrame(drag.raf);
    drag.ghost?.remove();
    drag.line?.remove();
    drag.row.classList.remove("dnd-source");
    document.documentElement.classList.remove("dnd-active");
  }

  function up(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.pointerId) return;
    const d = drag;
    cleanup();
    drag = null;
    if (!d.started) return;
    // The drag moved: the click that follows must not open the row.
    const swallow = (c: MouseEvent) => { c.stopPropagation(); c.preventDefault(); };
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, true), 0);
    const from = d.shown.indexOf(d.id);
    if (d.to >= 0 && d.to !== from) finish(d.id, d.to, d.shown);
  }

  function cancel() {
    const was = drag?.started ? drag.id : null;
    cleanup();
    drag = null;
    if (was) announce(`Move of ${name(was)} cancelled`);
  }

  function esc(e: KeyboardEvent) {
    if (e.key !== "Escape" || !drag) return;
    e.preventDefault();
    e.stopPropagation();
    cancel();
  }

  node.addEventListener("pointerdown", down);
  node.addEventListener("keydown", onkey);
  return {
    update(next: SortableOptions) {
      o = next;
    },
    destroy() {
      cleanup();
      drag = null;
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("keydown", onkey);
    },
  };
}
