// The words of the context strip (HeatStrip.svelte): what a mark is, how much of the window it uses, and when
// Trim is offered. Pure functions only (erasable TypeScript) so `node --test` runs them.
//
// What Trim really does (chat.svelte.ts toggleTrim): it folds the row in this window and remembers that for the
// open chat. It does NOT change what Claude Code already holds: the full output stays in its transcript until
// the chat is compacted. The card says exactly that, and offers Compact (which does free space) when the
// context is at least half full.
import type { HeatSegment, Item } from "./chat.logic";

/** Below this, folding a mark is not worth a click. */
export const TRIM_MIN_TOKENS = 2000;
/** Compact is offered in the card from this share of the window. */
export const COMPACT_FROM = 0.5;

export const LEGEND = "Each mark is a message. Brighter = more of your context window.";

function tokens(n: number): string {
  if (n < 1000) return String(n);
  if (n < 100_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, "")}k`;
  return `${Math.round(n / 1000)}k`;
}

/** The tool whose output weighs most in an assistant row, with how many tools ran in it. */
export function mainTool(item: Item | undefined): { name: string; count: number } | null {
  if (!item || item.kind !== "assistant") return null;
  let best: { name: string; n: number } | null = null;
  let count = 0;
  for (const p of item.parts) {
    if (p.kind !== "tool") continue;
    count++;
    const n = (p.tool.result ?? "").length + (p.tool.inputJson ?? "").length;
    if (!best || n > best.n) best = { name: p.tool.name, n };
  }
  return best ? { name: best.name, count } : null;
}

/** "Tool output from Bash", "File contents from Read (3 tools)", "Your message", "Reply". */
export function markTitle(seg: Pick<HeatSegment, "kind" | "label">, tool: { name: string; count: number } | null): string {
  if ((seg.kind === "tool output" || seg.kind === "file") && tool) {
    const what = seg.kind === "file" ? "File contents" : "Tool output";
    return `${what} from ${tool.name}${tool.count > 1 ? ` (${tool.count} tools)` : ""}`;
  }
  return seg.label;
}

/** "2.7k tokens, 1.4% of your context window". Shares under 0.1% read "under 0.1%". */
export function markSize(n: number, windowTokens: number): string {
  if (!n) return "No tokens";
  if (!windowTokens) return `${tokens(n)} tokens`;
  const pct = (n / windowTokens) * 100;
  const share = pct < 0.1 ? "under 0.1%" : pct < 10 ? `${pct.toFixed(1).replace(/\.0$/, "")}%` : `${Math.round(pct)}%`;
  return `${tokens(n)} tokens, ${share} of your context window`;
}

/** Trim is offered only for tool or file output of about 2k tokens or more that is not folded already. */
export function canTrim(seg: Pick<HeatSegment, "kind" | "tokens">, trimmed: boolean): boolean {
  return !trimmed && (seg.kind === "tool output" || seg.kind === "file") && seg.tokens >= TRIM_MIN_TOKENS;
}

export interface MarkCard {
  title: string;
  size: string;
  /** What the buttons do, in one or two short sentences. Empty when nothing is offered. */
  explain: string;
  trim: boolean;
  untrim: boolean;
  compact: boolean;
}

/** Everything the hover card shows for one mark. */
export function markCard(
  seg: Pick<HeatSegment, "kind" | "label" | "tokens">,
  o: { tool: { name: string; count: number } | null; windowTokens: number; trimmed: boolean; contextFrac: number },
): MarkCard {
  const trim = canTrim(seg, o.trimmed);
  const compact = o.contextFrac >= COMPACT_FROM;
  let explain = "";
  if (o.trimmed) explain = "Folded in this window. Claude still has the full output until the chat is compacted.";
  else if (trim) explain = "Trim folds this output here so the chat is easier to read. Claude keeps the full output until you compact the chat.";
  else if (seg.kind === "tool output" || seg.kind === "file") explain = seg.tokens ? "Small enough to leave as it is." : "";
  if (compact) explain += `${explain ? " " : ""}Compact summarizes the whole chat to free space.`;
  return { title: markTitle(seg, o.tool), size: markSize(seg.tokens, o.windowTokens), explain, trim, untrim: o.trimmed, compact };
}
