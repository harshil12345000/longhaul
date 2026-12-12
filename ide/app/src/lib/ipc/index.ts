// Low level IPC. Everything in the UI goes through the typed wrappers in ./api.ts, which use `call` and
// `channel` from here. In a plain browser (vite dev, Playwright, the preview pane) there is no Tauri, so
// `call` routes to a mock handler registered with `registerMock`. Mocks live in ./mock/*.ts and are
// loaded automatically (no registration file to edit).

import { invoke, Channel } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export const isTauri: boolean = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** A stand-in for a Tauri channel in the browser. Mock handlers call `send`. */
export class MockChannel<T> {
  onmessage: (message: T) => void = () => {};
  send(message: T): void {
    this.onmessage(message);
  }
}

export type MockHandler = (args: Record<string, any>) => unknown | Promise<unknown>;
const mocks = new Map<string, MockHandler>();

export function registerMock(command: string, handler: MockHandler): void {
  mocks.set(command, handler);
}

/** Make a channel the backend can push to. `onmessage` is called for every message, in order. */
export function channel<T>(onmessage: (message: T) => void): Channel<T> {
  if (isTauri) {
    const c = new Channel<T>();
    c.onmessage = onmessage;
    return c;
  }
  const m = new MockChannel<T>();
  m.onmessage = onmessage;
  return m as unknown as Channel<T>;
}

export async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isTauri) return invoke<T>(command, args);
  const handler = mocks.get(command);
  if (!handler) throw new Error(`no mock registered for "${command}"`);
  return (await handler(args)) as T;
}

const mockListeners = new Map<string, Set<(payload: any) => void>>();

/** Subscribe to a backend event (for example `browser://nav`). Returns an unsubscribe function. */
export async function on<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (isTauri) {
    const un: UnlistenFn = await listen<T>(event, (e) => handler(e.payload));
    return un;
  }
  const set = mockListeners.get(event) ?? new Set();
  set.add(handler);
  mockListeners.set(event, set);
  return () => set.delete(handler);
}

/** For mocks: emit a fake backend event. */
export function emitMock<T>(event: string, payload: T): void {
  mockListeners.get(event)?.forEach((h) => h(payload));
}

if (!isTauri) {
  // Load every ./mock/*.ts file. Each registers its handlers when imported.
  import.meta.glob("./mock/*.ts", { eager: true });
}
