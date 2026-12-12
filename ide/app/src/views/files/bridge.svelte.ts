// Text the panes want to put into a chat's composer (terminal "Send to chat", diff line comments).
// The chat view watches `composerBridge.pending`: when its `chatId` is the chat's id, or undefined
// and the chat is the active one, it inserts `text` into the composer and calls `composerBridge.take(n)`.
class ComposerBridge {
  pending = $state.raw<{ text: string; chatId?: string; n: number } | null>(null);
  private n = 0;
  insert(text: string, chatId?: string): void {
    this.pending = { text, chatId, n: ++this.n };
  }
  /** Marks request `n` as handled. */
  take(n: number): void {
    if (this.pending?.n === n) this.pending = null;
  }
}

export const composerBridge = new ComposerBridge();

/** A fenced block, with a fence longer than any backtick run inside `text`. */
export function fenced(text: string, lang = ""): string {
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const fence = "`".repeat(longest + 1);
  return `${fence}${lang}\n${text.replace(/\s+$/, "")}\n${fence}`;
}

if (typeof window !== "undefined") {
  // Lets behaviour checks see what reached the composer.
  (window as unknown as { __longhaulComposerBridge: ComposerBridge }).__longhaulComposerBridge = composerBridge;
}
