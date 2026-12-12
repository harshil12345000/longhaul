// Toasts: bottom right, at most 3, 5 s, pause on hover. Never one per step (R1 detail 7).
// Each toast owns one one-shot timer; no intervals.

export type ToastKind = "info" | "success" | "danger";

export interface ToastOptions {
  title: string;
  description?: string;
  kind?: ToastKind;
  /** One action, for example Undo or Retry. Clicking it also dismisses the toast. */
  action?: { label: string; run: () => void };
  /** Milliseconds; 0 keeps it until dismissed. Default 5000. */
  duration?: number;
  /** Test id for the action button (for example "undo-toast"). */
  testid?: string;
}

export interface ToastItem extends Required<Omit<ToastOptions, "action" | "description" | "testid">> {
  id: number;
  description?: string;
  testid?: string;
  action?: { label: string; run: () => void };
}

const MAX = 3;
let next = 1;
const timers = new Map<number, { handle: ReturnType<typeof setTimeout> | null; left: number; started: number }>();

class ToastStore {
  items = $state<ToastItem[]>([]);
}
export const toasts = new ToastStore();

function arm(id: number) {
  const t = timers.get(id);
  if (!t || t.left <= 0) return;
  t.started = Date.now();
  t.handle = setTimeout(() => dismiss(id), t.left);
}

/** Shows a toast and returns its id. */
export function toast(opts: ToastOptions | string): number {
  const o = typeof opts === "string" ? { title: opts } : opts;
  const id = next++;
  const item: ToastItem = { id, title: o.title, description: o.description, kind: o.kind ?? "info", action: o.action, duration: o.duration ?? 5000, testid: o.testid };
  const list = [...toasts.items, item];
  while (list.length > MAX) {
    const old = list.shift();
    if (old) clear(old.id);
  }
  toasts.items = list;
  timers.set(id, { handle: null, left: item.duration, started: 0 });
  arm(id);
  return id;
}

function clear(id: number) {
  const t = timers.get(id);
  if (t?.handle) clearTimeout(t.handle);
  timers.delete(id);
}

export function dismiss(id: number): void {
  clear(id);
  toasts.items = toasts.items.filter((t) => t.id !== id);
}

/** Pauses every toast timer (the pointer is over the toast region). */
export function pauseToasts(): void {
  for (const t of timers.values()) {
    if (!t.handle) continue;
    clearTimeout(t.handle);
    t.handle = null;
    t.left -= Date.now() - t.started;
  }
}

export function resumeToasts(): void {
  for (const id of timers.keys()) arm(id);
}
