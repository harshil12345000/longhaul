// The chips waiting above the main composer. One list for the app: the composer that is showing
// renders them and sends them with the next message, then clears them. Rules in composerRefs.logic.ts.
import { addRef, MAX_REFS, type ComposerRef } from "./composerRefs.logic";

class ComposerRefs {
  items = $state<ComposerRef[]>([]);

  /** False when there are already MAX_REFS chips. */
  add(ref: ComposerRef): boolean {
    if (this.items.length >= MAX_REFS) return false;
    this.items = addRef(this.items, ref);
    return true;
  }

  remove(id: string): void {
    this.items = this.items.filter((r) => r.id !== id);
  }

  clear(): void {
    this.items = [];
  }
}

export const composerRefs = new ComposerRefs();
export { MAX_REFS };
export type { ComposerRef };
