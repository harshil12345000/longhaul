// Builds an xterm theme from the design tokens. xterm only understands hex and rgb, and the tokens are oklch,
// so every color is resolved through a probe element (var() and relative colors) and then a 1x1 canvas.
import type { ITheme } from "@xterm/xterm";

const KEYS: Array<[keyof ITheme, string]> = [
  ["background", "--term-bg"], ["foreground", "--term-fg"], ["cursor", "--term-cursor"], ["cursorAccent", "--term-bg"],
  ["selectionBackground", "--term-selection"], ["selectionInactiveBackground", "--term-selection-inactive"],
  ["scrollbarSliderBackground", "--term-scroll"], ["scrollbarSliderHoverBackground", "--term-scroll-hover"],
  ["scrollbarSliderActiveBackground", "--term-scroll-hover"],
  ["black", "--ansi-black"], ["red", "--ansi-red"], ["green", "--ansi-green"], ["yellow", "--ansi-yellow"],
  ["blue", "--ansi-blue"], ["magenta", "--ansi-magenta"], ["cyan", "--ansi-cyan"], ["white", "--ansi-white"],
  ["brightBlack", "--ansi-bright-black"], ["brightRed", "--ansi-bright-red"], ["brightGreen", "--ansi-bright-green"],
  ["brightYellow", "--ansi-bright-yellow"], ["brightBlue", "--ansi-bright-blue"], ["brightMagenta", "--ansi-bright-magenta"],
  ["brightCyan", "--ansi-bright-cyan"], ["brightWhite", "--ansi-bright-white"],
];

let ctx: CanvasRenderingContext2D | null = null;

/** Any CSS color to "#rrggbb" or "rgba(r,g,b,a)". */
function toRgb(css: string): string {
  ctx ??= Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true });
  if (!ctx) return css;
  ctx.clearRect(0, 0, 1, 1);
  ctx.fillStyle = "#000";
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
  if (a < 255) return `rgba(${r},${g},${b},${(a / 255).toFixed(3)})`;
  return "#" + [r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("");
}

/** Reads the `--term-*` and `--ansi-*` properties that the pane defines on `host`. */
export function readTheme(host: HTMLElement): ITheme {
  const probe = document.createElement("span");
  probe.style.display = "none";
  host.appendChild(probe);
  const theme: ITheme = {};
  for (const [key, prop] of KEYS) {
    probe.style.color = `var(${prop})`;
    const resolved = getComputedStyle(probe).color;
    (theme as Record<string, string>)[key] = toRgb(resolved);
  }
  probe.remove();
  return theme;
}

/** Calls `fn` whenever the theme attribute on <html> changes. Returns the stop function. */
export function onThemeChange(fn: () => void): () => void {
  const mo = new MutationObserver(fn);
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => mo.disconnect();
}
