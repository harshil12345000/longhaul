// Quotes from the browser pane that wait above the composer: a picked element or an annotated
// screenshot. Pure rules here (tested in composerRefs.logic.test.ts); the store is composerRefs.svelte.ts.
// On send each chip becomes text before the message, and its picture goes with the message's images.

/** What the page picker returns (see src-tauri/src/browser/page.js lhSelection). */
export interface PickedElement {
  selector: string;
  tag: string;
  classes: string[];
  role: string;
  name: string;
  text: string;
  rect: { x: number; y: number; width: number; height: number };
  snippet: string;
  styles: Record<string, string>;
  url: string;
  title: string;
}

export interface ComposerRef {
  id: string;
  kind: "element" | "annotation";
  /** The pill text, like `button.primary "Start" · Pricing`. */
  label: string;
  url: string;
  title: string;
  /** Element only. */
  selector?: string;
  snippet?: string;
  styles?: Record<string, string>;
  /** Annotation only: the one line note. */
  note?: string;
  /** A PNG (base64, no data: prefix): the element crop or the flattened annotation. */
  png?: string;
}

export const MAX_REFS = 5;
export const MAX_SNIPPET = 1500;
/** Styles worth quoting, in this order. */
export const KEY_STYLES = ["color", "background", "font-size", "font-weight", "font-family", "padding", "margin", "border-radius"];

/** Add `ref` unless there are already MAX_REFS (then the list is returned unchanged). */
export function addRef(list: ComposerRef[], ref: ComposerRef): ComposerRef[] {
  return list.length >= MAX_REFS ? list : [...list, ref];
}

/** A short page name: the title's first part, else the last part of the path, else the host. */
export function pageName(title: string, url: string): string {
  const t = title.split(/\s[·|–—-]\s/)[0]?.trim();
  if (t) return t.length > 32 ? `${t.slice(0, 31)}…` : t;
  try {
    const u = new URL(url);
    const last = u.pathname.split("/").filter(Boolean).pop();
    return last ? decodeURIComponent(last) : u.host || url;
  } catch {
    return url;
  }
}

/** The selector shortened for a pill: the last step of a path, at most 40 characters. */
export function shortSelector(selector: string): string {
  const last = selector.split(/\s+>\s+|\s+/).pop() ?? selector;
  return last.length > 40 ? `${last.slice(0, 39)}…` : last;
}

/** `button.primary "Start" · Pricing`. */
export function chipLabel(el: Pick<PickedElement, "selector" | "name" | "text" | "title" | "url">): string {
  const name = (el.name || el.text || "").replace(/\s+/g, " ").trim();
  const quoted = name ? ` "${name.length > 24 ? `${name.slice(0, 23)}…` : name}"` : "";
  return `${shortSelector(el.selector)}${quoted} · ${pageName(el.title, el.url)}`;
}

/** A chip for a picked element. */
export function elementRef(el: PickedElement, png: string | undefined, id: string): ComposerRef {
  const styles: Record<string, string> = {};
  for (const k of KEY_STYLES) {
    const v = el.styles?.[k];
    if (v && v !== "normal" && v !== "0px" && v !== "rgba(0, 0, 0, 0)" && v !== "none") styles[k] = v;
  }
  return {
    id, kind: "element", label: chipLabel(el), url: el.url, title: el.title, selector: el.selector,
    snippet: el.snippet.length > MAX_SNIPPET ? `${el.snippet.slice(0, MAX_SNIPPET - 1)}…` : el.snippet, styles, png,
  };
}

/** A chip for an annotated screenshot. */
export function annotationRef(url: string, title: string, note: string, png: string, id: string): ComposerRef {
  const n = note.replace(/\s+/g, " ").trim().slice(0, 200);
  return { id, kind: "annotation", label: `Annotated screenshot · ${pageName(title, url)}`, url, title, note: n, png };
}

/** The text one chip becomes in the message. */
export function refToText(ref: ComposerRef): string {
  if (ref.kind === "annotation") {
    const where = ref.title ? `${ref.url} ("${ref.title}")` : ref.url;
    return `[Annotated screenshot of ${where}${ref.note ? `: ${ref.note}` : ""}. The picture is attached.]`;
  }
  const lines = [`[Element: ${ref.selector} on ${ref.url}${ref.title ? ` ("${ref.title}")` : ""}]`];
  if (ref.snippet) lines.push("```html", ref.snippet, "```");
  const st = Object.entries(ref.styles ?? {}).map(([k, v]) => `${k}: ${v}`);
  if (st.length) lines.push(`Styles: ${st.join("; ")}`);
  if (ref.png) lines.push("(A picture of the element is attached.)");
  return lines.join("\n");
}

/** The message with every chip before it. */
export function withRefs(body: string, refs: ComposerRef[]): string {
  if (!refs.length) return body;
  const head = refs.map(refToText).join("\n\n");
  return body ? `${head}\n\n${body}` : head;
}

/** The pictures the chips add to the message, in chip order. */
export function refImages(refs: ComposerRef[]): Array<{ id: string; name: string; media_type: string; data: string; url: string }> {
  return refs
    .filter((r): r is ComposerRef & { png: string } => !!r.png)
    .map((r) => ({ id: r.id, name: r.kind === "annotation" ? "Annotated screenshot.png" : "Element.png", media_type: "image/png", data: r.png, url: `data:image/png;base64,${r.png}` }));
}
