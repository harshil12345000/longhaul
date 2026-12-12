// Pure helpers for project icons. Erasable TypeScript only (tested by projectIcon.logic.test.ts).

/** Up to two initials: "demo-shop" -> "DS", "ledger" -> "LE", "My App 2" -> "MA". */
export function initials(name: string): string {
  const words = name.replace(/[^\p{L}\p{N}]+/gu, " ").trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[1][0]).toUpperCase();
}

/** A stable hue (0..359) from a string, so the same project always gets the same color. */
export function hueFor(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  // Spread over 12 hues 30 degrees apart so neighbors look different.
  return ((h >>> 0) % 12) * 30;
}
