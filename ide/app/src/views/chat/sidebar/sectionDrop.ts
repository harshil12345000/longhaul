// Drag a chat onto a section header to move it there, and the hint when dragging cannot reorder.
//
//   <ul use:sectionDrop={{ manual, onsection, label, sectionName }} use:sortable={...}>
//     <li data-section-drop={sectionId}> header </li>
//     <li data-dnd-id={id} data-section-ok> row </li>
//
// Put it BEFORE `use:sortable` on the same list: its pointer listeners then run first, so a drop on a header can
// cancel the reorder (Manual order) before sortable sees the pointer go up.
// - Manual order: sortable draws the ghost and the line; over a section header the header lights up and a small
//   tip says where the chat goes.
// - Any other sort: dragging does not reorder; a tip follows the pointer: "Switch to Manual order to drag", or
//   "Move to Streaks" over a section header.

export interface SectionDropOptions {
  manual: boolean;
  onsection: (id: string, sectionId: string) => void;
  label: (id: string) => string;
  sectionName: (sectionId: string) => string;
}

const THRESHOLD = 4;
export const DRAG_HINT = "Switch to Manual order to drag";

export function sectionDrop(node: HTMLElement, opts: SectionDropOptions) {
  let o = opts;
  let d: { pointerId: number; id: string; ok: boolean; x0: number; y0: number; started: boolean; tip?: HTMLElement; over: HTMLElement | null } | null = null;

  const own = (el: Element | null) => !!el && node.contains(el);

  function down(e: PointerEvent) {
    if (d || e.button !== 0) return;
    const t = e.target as HTMLElement;
    const row = t.closest<HTMLElement>("[data-dnd-id]");
    if (!row || !own(row) || row.closest("ul") !== node) return;
    if (e.pointerType === "touch" && !t.closest("[data-dnd-handle]")) return;
    if (t.closest("input, textarea, [data-dnd-ignore]")) return;
    d = { pointerId: e.pointerId, id: row.dataset.dndId!, ok: row.hasAttribute("data-section-ok"), x0: e.clientX, y0: e.clientY, started: false, over: null };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", cancel, true);
    window.addEventListener("keydown", esc, true);
  }

  function tipText(): string | null {
    if (!d) return null;
    const sec = d.over?.dataset.sectionDrop;
    if (sec) return d.ok ? `Move to ${o.sectionName(sec)}` : "Send a message first: this chat is not saved yet";
    return o.manual ? null : DRAG_HINT;
  }

  function place(x: number, y: number) {
    if (!d) return;
    const under = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-section-drop]") ?? null;
    const over = under && own(under) ? under : null;
    if (over !== d.over) {
      d.over?.classList.remove("drop-on");
      over?.classList.add("drop-on");
      d.over = over;
    }
    const text = tipText();
    if (!text) {
      d.tip?.remove();
      d.tip = undefined;
      return;
    }
    if (!d.tip) {
      const tip = document.createElement("div");
      tip.className = "rt-tooltip rt-drag-tip";
      tip.setAttribute("role", "status");
      tip.setAttribute("data-testid", "drag-hint");
      Object.assign(tip.style, { position: "fixed", zIndex: "1002", pointerEvents: "none", animation: "none" });
      document.body.appendChild(tip);
      d.tip = tip;
    }
    d.tip.textContent = text;
    Object.assign(d.tip.style, { left: `${x + 14}px`, top: `${y + 12}px` });
  }

  function move(e: PointerEvent) {
    if (!d || e.pointerId !== d.pointerId) return;
    if (!d.started) {
      if (Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < THRESHOLD) return;
      d.started = true;
    }
    place(e.clientX, e.clientY);
  }

  function cleanup() {
    window.removeEventListener("pointermove", move, true);
    window.removeEventListener("pointerup", up, true);
    window.removeEventListener("pointercancel", cancel, true);
    window.removeEventListener("keydown", esc, true);
    d?.tip?.remove();
    d?.over?.classList.remove("drop-on");
  }

  function up(e: PointerEvent) {
    if (!d || e.pointerId !== d.pointerId) return;
    const was = d;
    cleanup();
    d = null;
    if (!was.started) return;
    const swallow = (c: MouseEvent) => { c.stopPropagation(); c.preventDefault(); };
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, true), 0);
    const sec = was.over?.dataset.sectionDrop;
    if (!sec || !was.ok) return;
    // Stop sortable's reorder: it listens for Escape while it drags.
    if (o.manual) window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    o.onsection(was.id, sec);
  }

  function cancel() {
    cleanup();
    d = null;
  }

  function esc(e: KeyboardEvent) {
    if (e.key === "Escape" && d && e.isTrusted) cancel();
  }

  node.addEventListener("pointerdown", down);
  return {
    update(next: SectionDropOptions) {
      o = next;
    },
    destroy() {
      cleanup();
      d = null;
      node.removeEventListener("pointerdown", down);
    },
  };
}
