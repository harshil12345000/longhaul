// The app was called Ratchet before it became Longhaul. Small preferences in localStorage used keys that start
// with "ratchet."; on start they move once to the same key under "longhaul." (an existing new key wins).

/** The part of the Web Storage API this needs (localStorage in the app, a map in tests). */
export interface KeyStore {
  readonly length: number;
  key(index: number): string | null;
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

const OLD = "ratchet.";
const NEW = "longhaul.";

/** Moves every `ratchet.*` key to `longhaul.*`. Returns how many values moved. Never throws. */
export function adoptLegacyKeys(storage: KeyStore): number {
  try {
    const old: string[] = [];
    for (let i = 0; i < storage.length; i++) {
      const k = storage.key(i);
      if (k?.startsWith(OLD)) old.push(k);
    }
    let moved = 0;
    for (const k of old) {
      const target = NEW + k.slice(OLD.length);
      const value = storage.getItem(k);
      if (value !== null && storage.getItem(target) === null) {
        storage.setItem(target, value);
        moved++;
      }
      storage.removeItem(k);
    }
    return moved;
  } catch {
    return 0;
  }
}
