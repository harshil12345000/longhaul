// What a turn produced that the chat can show, not just name: image files (shown inline as thumbnails) and web
// output (a localhost page or a new HTML file, opened in the Preview tab of the right panel). Erasable TypeScript.
import type { AssistantItem, Item, ToolCall } from "./chat.logic.ts";
import { toolKind } from "./chat.logic.ts";

export const IMAGE_EXT = /\.(?:png|jpe?g|gif|webp|svg|avif)$/i;

export type ImageRef =
  | { kind: "local"; path: string; alt: string }
  /** Remote images never load by themselves: the card asks first ("Show"). */
  | { kind: "remote"; url: string; alt: string };

const MAX_REFS = 6;
const EXT = "(?:png|jpe?g|gif|webp|svg|avif)";
const MD_IMAGE = /!\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+["'][^"'\n]*["'])?\s*\)/g;
const QUOTED = new RegExp(`["'\`]([^"'\`\\n<>|?*]+?\\.${EXT})["'\`]`, "gi");
// A bare path: optional drive or ./ ../ / start, folders, then a file name with an image extension.
const BARE = new RegExp(`(?<![\\w/\\\\.:@-])((?:[A-Za-z]:[\\\\/]|\\.{0,2}[\\\\/])?(?:[\\w@.+-]+[\\\\/])*[\\w@.+-]+\\.${EXT})(?![\\w/\\\\])`, "gi");
const URL_RE = /\bhttps?:\/\/[^\s)'"`<>\]]+/gi;
const FENCE = /^ {0,3}(```|~~~)[^\n]*\n[\s\S]*?^ {0,3}\1[^\n]*$/gm;

function fileUrlToPath(u: string): string {
  let p = decodeURI(u.replace(/^file:\/\//i, ""));
  if (/^\/[A-Za-z]:/.test(p)) p = p.slice(1);
  return p;
}

const keyOf = (p: string) => p.replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();

/**
 * Images a text names: markdown images (local or remote) and image file paths (Windows, POSIX or relative,
 * bare, quoted or in inline code). Code fences are skipped (an import of logo.svg is not output). Deduped, at
 * most six, in the order they appear.
 */
export function imageRefs(text: string, opts: { markdown?: boolean } = {}): ImageRef[] {
  const out: ImageRef[] = [];
  const seen = new Set<string>();
  const add = (r: ImageRef) => {
    const k = r.kind === "local" ? keyOf(r.path) : r.url;
    if (seen.has(k) || out.length >= MAX_REFS) return;
    seen.add(k);
    out.push(r);
  };
  let rest = text.replace(FENCE, " ");
  if (opts.markdown !== false) {
    rest = rest.replace(MD_IMAGE, (_m, alt: string, src: string) => {
      if (/^https?:\/\//i.test(src)) add({ kind: "remote", url: src, alt: alt.trim() });
      else if (/^file:\/\//i.test(src)) add({ kind: "local", path: fileUrlToPath(src), alt: alt.trim() });
      else if (!/^data:/i.test(src) && IMAGE_EXT.test(src)) add({ kind: "local", path: decodeURI(src), alt: alt.trim() });
      return " ";
    });
  }
  rest = rest.replace(URL_RE, " ");
  const found: Array<{ at: number; path: string }> = [];
  rest = rest.replace(QUOTED, (m, p: string, at: number) => {
    if (!/\s{2,}/.test(p)) found.push({ at, path: p.trim() });
    return " ".repeat(m.length);
  });
  for (const m of rest.matchAll(BARE)) found.push({ at: m.index ?? 0, path: m[1] });
  found.sort((a, b) => a.at - b.at);
  for (const f of found) add({ kind: "local", path: f.path, alt: baseName(f.path) });
  return out;
}

export function baseName(p: string): string {
  const n = p.replace(/\\/g, "/");
  return n.slice(n.lastIndexOf("/") + 1);
}

export function isAbsolutePath(p: string): boolean {
  return /^[A-Za-z]:[\\/]/.test(p) || p.startsWith("/") || p.startsWith("\\\\");
}

/** A path as the backend gets it: absolute with forward slashes (relative ones sit under the project folder). */
export function resolvePath(p: string, cwd: string): string {
  const n = p.replace(/\\/g, "/");
  if (isAbsolutePath(p)) return n;
  return `${cwd.replace(/\\/g, "/").replace(/\/+$/, "")}/${n.replace(/^\.\//, "")}`;
}

function str(v: unknown, k: string): string {
  return v && typeof v === "object" && typeof (v as Record<string, unknown>)[k] === "string" ? ((v as Record<string, unknown>)[k] as string) : "";
}

/** Images a finished tool call produced or looked at: a Write or Read of an image file, or paths in a command's output. */
export function toolImages(t: Pick<ToolCall, "name" | "input" | "result" | "isError" | "endedAt">): ImageRef[] {
  if (t.isError || t.endedAt === null) return [];
  const k = toolKind(t.name);
  const file = str(t.input, "file_path");
  if ((k === "write" || k === "read") && IMAGE_EXT.test(file)) return [{ kind: "local", path: file, alt: baseName(file) }];
  if (k === "bash" && t.result) return imageRefs(t.result, { markdown: false });
  return [];
}

export interface PlacedImage { key: string; after: number; ref: ImageRef }

/** The images of one assistant message, each placed after the part that named it, deduped across the message. */
export function messageImages(item: AssistantItem): PlacedImage[] {
  const out: PlacedImage[] = [];
  const seen = new Set<string>();
  item.parts.forEach((p, i) => {
    const refs = p.kind === "text" ? (item.streaming && i === item.parts.length - 1 ? [] : imageRefs(p.text)) : p.kind === "tool" ? toolImages(p.tool) : [];
    for (const r of refs) {
      const k = r.kind === "local" ? keyOf(r.path) : r.url;
      if (seen.has(k) || out.length >= MAX_REFS) continue;
      seen.add(k);
      out.push({ key: k, after: i, ref: r });
    }
  });
  return out;
}

const memo = new WeakMap<AssistantItem, PlacedImage[]>();
/** messageImages, remembered per item object (items are immutable: a changed item is a new object). */
function placedOf(item: AssistantItem): PlacedImage[] {
  let v = memo.get(item);
  if (!v) {
    v = messageImages(item);
    memo.set(item, v);
  }
  return v;
}

/**
 * The images each assistant row shows, deduped within a turn (between two of your messages): an image the
 * reply's text names shows there, not again under the command that saved it; otherwise the first mention wins.
 */
export function imagesByItem(items: Item[]): Map<string, PlacedImage[]> {
  const out = new Map<string, PlacedImage[]>();
  let start = 0;
  const flush = (end: number) => {
    const rows = items.slice(start, end).filter((i): i is AssistantItem => i.kind === "assistant");
    const inText = new Set<string>();
    for (const r of rows) for (const p of placedOf(r)) if (r.parts[p.after]?.kind === "text") inText.add(p.key);
    const shown = new Set<string>();
    for (const r of rows) {
      const keep = placedOf(r).filter((p) => {
        const fromText = r.parts[p.after]?.kind === "text";
        if ((!fromText && inText.has(p.key)) || shown.has(p.key)) return false;
        shown.add(p.key);
        return true;
      });
      if (keep.length) out.set(r.key, keep);
    }
  };
  items.forEach((it, i) => {
    if (it.kind === "user") {
      flush(i);
      start = i + 1;
    }
  });
  flush(items.length);
  return out;
}

// ------------------------------------------------------------------------------------------------ web output

const LOCAL_URL = /\bhttps?:\/\/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\])(?::\d{2,5})?(?:\/[^\s)'"`<>\]]*)?/gi;

/** A local URL as the preview opens it: 0.0.0.0 becomes localhost, trailing punctuation and a bare "/" go. */
export function normalizeLocalUrl(u: string): string {
  let s = u.replace(/[.,;:!?]+$/, "").replace(/\/\/0\.0\.0\.0/, "//localhost");
  s = s.replace(/^(https?:\/\/[^/]+)\/$/, "$1");
  return s;
}

/** Local web addresses (localhost, 127.0.0.1, 0.0.0.0, [::1]) in a text, normalized and deduped. */
export function localUrls(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(LOCAL_URL)) {
    const u = normalizeLocalUrl(m[0]);
    if (!out.includes(u)) out.push(u);
  }
  return out;
}

/** A file:// URL for an absolute path. */
export function fileUrl(abs: string): string {
  const n = abs.replace(/\\/g, "/");
  return encodeURI(`file://${n.startsWith("/") ? "" : "/"}${n}`);
}

/** Web output of one tool call: a new HTML file (Write) or local addresses in a command's output. */
export function toolPreviews(t: Pick<ToolCall, "name" | "input" | "result" | "isError">, cwd: string): string[] {
  if (t.isError) return [];
  const k = toolKind(t.name);
  const file = str(t.input, "file_path");
  if (k === "write" && /\.html?$/i.test(file)) return [fileUrl(resolvePath(file, cwd))];
  if (k === "bash" && t.result) return localUrls(t.result);
  return [];
}

/** Web output of one assistant message: local addresses in its text, new HTML files, addresses in command output. */
export function messagePreviews(item: AssistantItem, cwd: string): string[] {
  const out: string[] = [];
  for (const p of item.parts) {
    const urls = p.kind === "text" ? localUrls(p.text) : p.kind === "tool" ? toolPreviews(p.tool, cwd) : [];
    for (const u of urls) if (!out.includes(u)) out.push(u);
  }
  return out;
}

/** Web output of the turn in flight (after the last user message), oldest first. */
export function turnPreviews(items: Item[], cwd: string): string[] {
  let i = items.length - 1;
  while (i >= 0 && items[i].kind !== "user") i--;
  const out: string[] = [];
  for (const it of items.slice(i + 1)) {
    if (it.kind !== "assistant") continue;
    for (const u of messagePreviews(it, cwd)) if (!out.includes(u)) out.push(u);
  }
  return out;
}

/** The URLs that still deserve an automatic preview: not opened before in this chat, not closed by the person. */
export function newPreviews(found: string[], seen: ReadonlySet<string>, dismissed: readonly string[]): string[] {
  return found.filter((u) => !seen.has(u) && !dismissed.includes(u));
}

/** A short label for a preview URL: "localhost:5173", or the file name of a file URL. */
export function previewLabel(u: string): string {
  if (/^file:/i.test(u)) return baseName(decodeURI(u));
  return u.replace(/^https?:\/\//, "");
}
