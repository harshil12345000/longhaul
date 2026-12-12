// Pure helpers for the terminal view. Erasable TypeScript only (node --experimental-strip-types --test).

/** The next free tab title for a shell, for example "pwsh", "pwsh 2", "pwsh 3". */
export function nextTitle(shell: string, taken: readonly string[]): string {
  const base = shellLabel(shell);
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) {
    const t = `${base} ${n}`;
    if (!taken.includes(t)) return t;
  }
}

/** "C:/Program Files/PowerShell/7/pwsh.exe" becomes "pwsh". Empty means the default shell. */
export function shellLabel(shell: string | null | undefined): string {
  if (!shell) return "pwsh";
  const file = shell.replace(/\\/g, "/").split("/").pop() ?? shell;
  return file.replace(/\.(exe|cmd|bat)$/i, "") || "shell";
}

/** A rename is trimmed and capped; an empty name keeps the old one. */
export function cleanTitle(input: string, previous: string): string {
  const t = input.replace(/\s+/g, " ").trim().slice(0, 40);
  return t || previous;
}

/** Plain words for how a process ended. */
export function exitWords(code: number | null): string {
  if (code === null) return "Ended";
  if (code === 0) return "Exited";
  return `Exited with code ${code}`;
}

/** Folder name shown next to the shell, for example "demo-shop" for "C:/dev/demo-shop". */
export function folderName(cwd: string): string {
  return cwd.replace(/\\/g, "/").replace(/\/+$/, "").split("/").pop() || cwd;
}

/** Bytes in a chunk from the backend channel, for flow control acks. */
export function byteLength(data: ArrayBuffer | Uint8Array | number[] | string): number {
  if (typeof data === "string") return data.length;
  if (Array.isArray(data)) return data.length;
  return data.byteLength;
}

/** Turns a channel chunk into bytes xterm can write. */
export function toBytes(data: ArrayBuffer | Uint8Array | number[]): Uint8Array {
  if (data instanceof Uint8Array) return data;
  if (Array.isArray(data)) return Uint8Array.from(data);
  return new Uint8Array(data);
}

/**
 * Debounces calls by `ms` (resize: 50 ms). Returns the trigger and a cancel function.
 * `schedule` and `clear` are injectable for tests.
 */
export function debounce(
  fn: () => void,
  ms: number,
  schedule: (f: () => void, ms: number) => unknown = setTimeout,
  clear: (h: unknown) => void = (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
): { trigger: () => void; cancel: () => void } {
  let handle: unknown = null;
  return {
    trigger() {
      if (handle !== null) clear(handle);
      handle = schedule(() => {
        handle = null;
        fn();
      }, ms);
    },
    cancel() {
      if (handle !== null) clear(handle);
      handle = null;
    },
  };
}

const ANSI = /\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07/g;
const LOCAL_URL = /\bhttps?:\/\/(?:localhost|127\.0\.0\.1|\[::1\]|0\.0\.0\.0):\d{2,5}(?:\/[^\s"'<>)\]]*)?/gi;

/** Local server addresses in a chunk of terminal output ("Local: http://localhost:5173/"), colors stripped. */
export function localUrls(text: string): string[] {
  const clean = text.replace(ANSI, "");
  const out: string[] = [];
  for (const m of clean.matchAll(LOCAL_URL)) {
    const u = m[0].replace(/0\.0\.0\.0/, "localhost").replace(/[.,;:]+$/, "").replace(/\/$/, "");
    if (!out.includes(u)) out.push(u);
  }
  return out;
}
