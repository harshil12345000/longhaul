// Reads the plain .svg files of the provider logos without trusting them. A logo may only be an <svg> holding
// <title> and <path> elements: no scripts, no event handlers, no external references, no styles, no other
// elements. Anything else is refused, so a bad file dropped into this folder fails loudly instead of rendering.
// Erasable TypeScript only, tested by svg.logic.test.ts (which also checks the real files).

export interface SvgPath {
  d: string;
  fillRule?: string;
  clipRule?: string;
}

export interface ParsedSvg {
  viewBox: string;
  /** fill-rule set on the root element, which every path inherits. */
  fillRule?: string;
  paths: SvgPath[];
}

const ALLOWED_TAGS = new Set(["svg", "title", "path"]);
const ALLOWED_PATH_ATTRS = new Set(["d", "fill", "fill-rule", "clip-rule"]);
const ALLOWED_ROOT_ATTRS = new Set(["xmlns", "viewBox", "fill", "fill-rule", "role", "style"]);

/** The reason a file is refused, or null when it is a plain logo. */
export function unsafeReason(raw: string): string | null {
  if (/<\s*script/i.test(raw)) return "has a script tag";
  if (/\son[a-z]+\s*=/i.test(raw)) return "has an event handler";
  if (/(xlink:)?href\s*=/i.test(raw)) return "has a link";
  if (/url\s*\(/i.test(raw)) return "has a url() reference";
  if (/<!\s*(entity|doctype)/i.test(raw) || /<\?/.test(raw)) return "has a doctype, entity or processing instruction";
  if (/javascript:|data:/i.test(raw)) return "has a script or data address";
  if (/<!--/.test(raw)) return "has a comment";
  const tags = [...raw.matchAll(/<\s*\/?\s*([a-zA-Z][\w:-]*)/g)].map((m) => m[1].toLowerCase());
  const odd = tags.find((t) => !ALLOWED_TAGS.has(t));
  if (odd) return `has a <${odd}> element`;
  // style may only be the harmless layout hint some icon sets add to the root.
  for (const m of raw.matchAll(/style\s*=\s*"([^"]*)"/gi)) {
    if (!/^[\s\w:;.-]*$/.test(m[1]) || /expression|import|@/i.test(m[1])) return "has an unusual style";
  }
  for (const m of raw.matchAll(/<\s*path\b([^>]*)>/gi)) {
    for (const a of m[1].matchAll(/([a-zA-Z:-]+)\s*=/g)) {
      if (!ALLOWED_PATH_ATTRS.has(a[1])) return `has a path attribute ${a[1]}`;
    }
  }
  const root = /<\s*svg\b([^>]*)>/i.exec(raw);
  if (!root) return "is not an svg";
  for (const a of root[1].matchAll(/([a-zA-Z:-]+)\s*=/g)) {
    if (!ALLOWED_ROOT_ATTRS.has(a[1])) return `has a root attribute ${a[1]}`;
  }
  return null;
}

/** Takes the viewBox and the paths of a plain logo. Throws when the file is not safe. */
export function parseLogo(raw: string): ParsedSvg {
  const why = unsafeReason(raw);
  if (why) throw new Error(`Logo file refused: it ${why}.`);
  const viewBox = /viewBox\s*=\s*"([^"]+)"/i.exec(raw)?.[1] ?? "0 0 24 24";
  const paths: SvgPath[] = [];
  for (const m of raw.matchAll(/<\s*path\b([^>]*?)\/?>/gi)) {
    const attr = (name: string) => new RegExp(`(?:^|\\s)${name}\\s*=\\s*"([^"]*)"`, "i").exec(m[1])?.[1];
    const d = attr("d");
    if (!d) continue;
    paths.push({ d, fillRule: attr("fill-rule"), clipRule: attr("clip-rule") });
  }
  if (paths.length === 0) throw new Error("Logo file refused: it has no path.");
  const rootRule = /<\s*svg\b[^>]*?\sfill-rule\s*=\s*"([^"]+)"/i.exec(raw)?.[1];
  return { viewBox, fillRule: rootRule, paths };
}
