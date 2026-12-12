// Annotating a frozen screenshot of the browser pane: the shapes, how the picture on screen maps to
// the screenshot's own pixels, and the size of the flattened PNG. Drawing lives in Annotator.svelte.

export type Tool = "rect" | "arrow" | "pen" | "text";
export type Colour = "brass" | "red" | "blue";

/** Strong enough to read on light and dark pages alike. */
export const COLOURS: Record<Colour, string> = { brass: "#c18a1f", red: "#e0413a", blue: "#2f7de1" };
export const TOOLS: Array<{ id: Tool; label: string; key: string }> = [
  { id: "rect", label: "Rectangle", key: "R" },
  { id: "arrow", label: "Arrow", key: "W" },
  { id: "pen", label: "Pen", key: "D" },
  { id: "text", label: "Text note", key: "T" },
];

export type Point = [number, number];

export interface Shape {
  tool: Tool;
  colour: Colour;
  /** In screenshot pixels. Rectangle and arrow: start and end. Pen: the path. Text: where it starts. */
  points: Point[];
  text?: string;
}

/** Largest side of the flattened picture (keeps the message small; Claude scales big images down anyway). */
export const MAX_FLAT_WIDTH = 1600;

/** The flattened PNG's size: the screenshot's own size, scaled down (never up) to at most `maxWidth` wide,
 *  aspect kept, whole pixels, at least 1×1. */
export function flattenSize(width: number, height: number, maxWidth = MAX_FLAT_WIDTH): { width: number; height: number; scale: number } {
  const w = Math.max(1, Math.round(width || 0));
  const h = Math.max(1, Math.round(height || 0));
  const scale = Math.min(1, maxWidth / w);
  return { width: Math.max(1, Math.round(w * scale)), height: Math.max(1, Math.round(h * scale)), scale };
}

/** Where the screenshot sits inside a box of `box` size (contain, centred) and its scale on screen. */
export function fit(image: { width: number; height: number }, box: { width: number; height: number }) {
  const scale = Math.min(box.width / Math.max(1, image.width), box.height / Math.max(1, image.height), 1) || 1;
  const width = image.width * scale;
  const height = image.height * scale;
  return { x: (box.width - width) / 2, y: (box.height - height) / 2, width, height, scale };
}

/** A pointer position on screen (relative to the box) to screenshot pixels, clamped to the picture. */
export function toImage(p: Point, placed: { x: number; y: number; scale: number }, image: { width: number; height: number }): Point {
  const x = (p[0] - placed.x) / placed.scale;
  const y = (p[1] - placed.y) / placed.scale;
  return [Math.min(image.width, Math.max(0, x)), Math.min(image.height, Math.max(0, y))];
}

/** The rectangle between two corners, any drag direction. */
export function normRect(a: Point, b: Point): { x: number; y: number; w: number; h: number } {
  return { x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), w: Math.abs(a[0] - b[0]), h: Math.abs(a[1] - b[1]) };
}

/** The two back corners of an arrow head at `to`, pointing away from `from`. */
export function arrowHead(from: Point, to: Point, size: number): [Point, Point] {
  const angle = Math.atan2(to[1] - from[1], to[0] - from[0]);
  const spread = Math.PI / 7;
  return [
    [to[0] - size * Math.cos(angle - spread), to[1] - size * Math.sin(angle - spread)],
    [to[0] - size * Math.cos(angle + spread), to[1] - size * Math.sin(angle + spread)],
  ];
}

/** Line width and font size for a picture of `width` pixels (readable after Claude scales it down). */
export function strokeFor(width: number): { line: number; font: number; head: number } {
  const line = Math.max(3, Math.round(width / 320));
  return { line, font: Math.max(16, Math.round(width / 60)), head: line * 5 };
}

/** A shape worth keeping: a click without a drag makes no rectangle or arrow. */
export function meaningful(s: Shape): boolean {
  if (s.tool === "text") return !!s.text?.trim();
  if (s.tool === "pen") return s.points.length > 1;
  const [a, b] = s.points;
  return !!a && !!b && Math.hypot(a[0] - b[0], a[1] - b[1]) >= 4;
}
