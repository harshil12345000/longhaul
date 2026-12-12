// Pure helpers for the browser view. Erasable TypeScript only (node --experimental-strip-types --test).

/** Error text a backend (or the browser preview mock) uses when a site refuses to be shown inside a frame. */
export const FRAME_REFUSED = "This site does not allow being shown inside another page.";

const LOCAL = /^(localhost|127(?:\.\d{1,3}){3}|\[::1\]|0\.0\.0\.0)(:\d{1,5})?([/?#].*)?$/i;
const IPV4 = /^\d{1,3}(\.\d{1,3}){3}(:\d{1,5})?([/?#].*)?$/;
const DOMAIN = /^[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,63}(:\d{1,5})?([/?#].*)?$/i;
const HOST_PORT = /^[a-z0-9-]+(\.[a-z0-9-]+)*:\d{1,5}([/?#].*)?$/i;
const SAFE_SCHEMES = ["http:", "https:", "file:", "about:"];

/**
 * Turns what the user typed in the address bar into a URL. Local servers get http, domains get https,
 * anything else becomes a search with `searchUrl` (`%s` is the query). Returns null for empty input.
 */
export function normalizeAddress(input: string, searchUrl = "https://duckduckgo.com/?q=%s"): string | null {
  let s = input.trim();
  if (!s) return null;
  // Windows "Copy as path" adds quotes.
  if (s.length > 1 && s.startsWith('"') && s.endsWith('"')) s = s.slice(1, -1).trim();
  const file = fileUrl(s);
  if (file) return file;
  const scheme = /^([a-z][a-z0-9+.-]*:)/i.exec(s)?.[1]?.toLowerCase();
  if (scheme && SAFE_SCHEMES.includes(scheme) && (scheme === "about:" || scheme === "file:" || s.includes("//"))) return s;
  if (!/\s/.test(s)) {
    if (LOCAL.test(s) || IPV4.test(s)) return `http://${s}`;
    if (DOMAIN.test(s)) return `https://${s}`;
    if (HOST_PORT.test(s)) return `http://${s}`;
  }
  return search(s, searchUrl);
}

/** `file:///C:/...` for a Windows drive path such as `C:\site\index.html`, else null. */
export function fileUrl(path: string): string | null {
  const m = /^([a-z]):[\\/](.*)$/i.exec(path);
  if (!m) return null;
  const parts = m[2].split(/[\\/]+/).filter(Boolean).map((p) => encodeURIComponent(p));
  return `file:///${m[1]}:/${parts.join("/")}`;
}

/**
 * The native webview label of a browser pane. The backend only accepts `browser-` plus 1 to 40 letters,
 * digits, dashes or underscores (anything else is refused, and no app command answers a `browser-` pane).
 */
export function paneLabel(placement: "page" | "panel", uid: string): string {
  if (placement === "page") return "browser-main";
  const clean = uid.replace(/[^A-Za-z0-9_-]/g, "_");
  let tail = `p-${clean}`;
  if (tail.length > 40) {
    let h = 0;
    for (const ch of uid) h = (Math.imul(h, 31) + ch.charCodeAt(0)) | 0;
    tail = `p-${clean.slice(0, 28)}-${(h >>> 0).toString(36)}`;
  }
  return `browser-${tail}`;
}

/** `searchUrl` marks the query with `{query}` (settings) or `%s`. */
export function search(query: string, searchUrl: string): string {
  const q = encodeURIComponent(query);
  if (searchUrl.includes("{query}")) return searchUrl.split("{query}").join(q);
  if (searchUrl.includes("%s")) return searchUrl.replace("%s", q);
  return `https://duckduckgo.com/?q=${q}`;
}

/** True for a server on this computer (the dev server case). */
export function isLocal(url: string): boolean {
  return security(url) === "local";
}

export type Security = "secure" | "local" | "insecure" | "none";

/** Lock for https, a house for local servers, an open lock for plain http on the internet. */
export function security(url: string): Security {
  try {
    const u = new URL(url);
    if (u.protocol === "https:") return "secure";
    if (u.protocol === "http:") return LOCAL.test(u.host) ? "local" : "insecure";
    return "none";
  } catch {
    return "none";
  }
}

/** The address as shown while not editing: no scheme, no trailing slash on a bare host. */
export function displayUrl(url: string): string {
  try {
    const u = new URL(url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return url;
    const path = u.pathname === "/" ? "" : u.pathname;
    return `${u.host}${path}${u.search}${u.hash}`;
  } catch {
    return url;
  }
}

/** Host for labels, for example "localhost:5173". */
export function hostOf(url: string): string {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

export interface Site {
  url: string;
  title: string;
  at: number;
}

/** Puts `site` first, drops older copies of the same URL and keeps at most `max`. */
export function pushRecent(list: readonly Site[], site: Site, max = 8): Site[] {
  return [site, ...list.filter((s) => s.url !== site.url)].slice(0, max);
}

/** Back and forward history kept by the view from navigation events. */
export interface History {
  entries: string[];
  index: number;
}

export function visit(h: History, url: string): History {
  if (h.entries[h.index] === url) return h;
  const entries = [...h.entries.slice(0, h.index + 1), url];
  return { entries, index: entries.length - 1 };
}

export function move(h: History, delta: number): History {
  const index = Math.max(0, Math.min(h.entries.length - 1, h.index + delta));
  return { entries: h.entries, index };
}

/** Width of the page frame for a preset ("fill" or a pixel width), never wider than the space. */
export function frameWidth(preset: number | "fill", available: number): number {
  if (preset === "fill") return Math.max(0, Math.floor(available));
  return Math.max(0, Math.min(preset, Math.floor(available)));
}
