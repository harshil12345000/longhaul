<!-- One terminal (internal; use TerminalPane): an xterm.js 6 instance wired to a PTY through `term` IPC. Built once and mounted by the
     Terminal view and the shell dock. WebGL only while `active` (Chromium caps live GL contexts), the DOM
     renderer otherwise. Flow control: every chunk is acked after xterm has parsed it. Resize is debounced 50 ms. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { FitAddon } from "@xterm/addon-fit";
  import { SearchAddon } from "@xterm/addon-search";
  import { WebLinksAddon } from "@xterm/addon-web-links";
  import { Unicode11Addon } from "@xterm/addon-unicode11";
  import type { WebglAddon } from "@xterm/addon-webgl";
  import { term as termApi, system } from "../../lib/ipc/api";
  import type { TermInfo } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { matches } from "../../lib/ui/keys";
  import { shellShortcuts } from "../../lib/shell/keyboard";
  import { byteLength, debounce, exitWords, localUrls, toBytes } from "./terminal.logic";
  import { onThemeChange, readTheme } from "./xtermTheme";
  import { openInBrowser } from "../browser/nav.svelte";

  interface Props {
    cwd: string;
    shell?: string | null;
    /** The visible pane gets WebGL and focus. */
    active?: boolean;
    onstart?: (info: TermInfo) => void;
    onexit?: (code: number | null) => void;
    onfail?: (message: string) => void;
    /** Ctrl+F inside the terminal. */
    onsearch?: () => void;
    /** A local server address printed by the shell (a dev server starting). */
    onurl?: (url: string) => void;
    /** Localhost links open in this chat's Preview. */
    chatId?: string;
    /** Right click with a selection: the parent shows a menu (Copy, Send to chat). Without it, right click copies. */
    onselectionmenu?: (x: number, y: number, selection: string) => void;
  }
  let { cwd, shell = null, active = true, onstart, onexit, onfail, onsearch, onurl, chatId, onselectionmenu }: Props = $props();
  const decoder = new TextDecoder();
  const seen = new Set<string>();

  let host: HTMLDivElement;
  let xterm: Terminal | null = null;
  let fit: FitAddon | null = null;
  let search: SearchAddon | null = null;
  let webgl: WebglAddon | null = null;
  let termId: string | null = null;
  let unacked = 0;
  let exited = false;
  let disposed = false;
  const shortcuts = shellShortcuts();

  const FALLBACK_MONO = '"Commit Mono", "Cascadia Mono", Consolas, ui-monospace, monospace';
  const fontFamily = () => {
    const f = app.settings?.terminal.font_family?.trim();
    return f ? `"${f.replace(/"/g, "")}", ${FALLBACK_MONO}` : FALLBACK_MONO;
  };

  // ---- exported handle (bind:this) ----
  export function focus() {
    xterm?.focus();
  }
  export function clear() {
    xterm?.clear();
    xterm?.focus();
  }
  export function find(query: string, backwards = false): boolean {
    if (!search || !query) {
      search?.clearDecorations();
      return false;
    }
    const t = xterm?.options.theme;
    const opts = {
      incremental: !backwards,
      decorations: {
        matchBackground: t?.selectionInactiveBackground?.startsWith("#") ? t.selectionInactiveBackground : undefined,
        activeMatchBackground: t?.yellow,
        activeMatchColorOverviewRuler: t?.yellow ?? "#ecc254",
        matchOverviewRuler: t?.brightBlack ?? "#95928d",
      },
    };
    return backwards ? search.findPrevious(query, opts) : search.findNext(query, opts);
  }
  /** Types `text` into the shell, for example a command followed by a carriage return. */
  export function send(text: string) {
    if (termId && !exited) termApi.write(termId, text).catch(() => {});
    xterm?.focus();
  }
  /** Pastes text as if typed (bracketed paste aware). */
  export function paste(text: string) {
    xterm?.paste(text);
  }
  export function clearSelection() {
    xterm?.clearSelection();
  }
  export function clearSearch() {
    search?.clearDecorations();
    xterm?.clearSelection();
  }

  function write(data: ArrayBuffer | Uint8Array | number[]) {
    if (!xterm) return;
    const n = byteLength(data);
    const bytes = toBytes(data);
    if (onurl) for (const url of localUrls(decoder.decode(bytes, { stream: true }))) {
      if (!seen.has(url)) {
        seen.add(url);
        onurl(url);
      }
    }
    xterm.write(bytes, () => {
      if (termId) termApi.ack(termId, n).catch(() => {});
      else unacked += n;
    });
  }

  function attachWebgl() {
    if (webgl || !xterm) return;
    import("@xterm/addon-webgl")
      .then(({ WebglAddon }) => {
        if (!xterm || disposed || !active || webgl) return;
        try {
          const addon = new WebglAddon();
          addon.onContextLoss(() => detachWebgl());
          xterm.loadAddon(addon);
          webgl = addon;
        } catch {
          // No WebGL2 here: the DOM renderer stays.
        }
      })
      .catch(() => {});
  }
  function detachWebgl() {
    try {
      webgl?.dispose();
    } catch {
      /* already gone */
    }
    webgl = null;
  }

  function keyHandler(e: KeyboardEvent): boolean {
    if (e.type !== "keydown") return true;
    const ctrl = e.ctrlKey || e.metaKey;
    if (ctrl && (e.key === "c" || e.key === "C") && (e.shiftKey || xterm?.hasSelection())) {
      const sel = xterm?.getSelection();
      if (sel) navigator.clipboard?.writeText(sel).catch(() => {});
      if (!e.shiftKey) xterm?.clearSelection();
      e.preventDefault();
      return false;
    }
    // Let the browser fire its paste event; xterm turns it into input.
    if (ctrl && (e.key === "v" || e.key === "V")) return false;
    if (ctrl && !e.shiftKey && (e.key === "f" || e.key === "F") && onsearch) {
      e.preventDefault();
      onsearch();
      return false;
    }
    // Tab keys of the terminal view (new tab, next and previous tab) bubble to it.
    if (ctrl && ((e.shiftKey && e.code === "Backquote") || e.key === "PageUp" || e.key === "PageDown")) return false;
    // App shortcuts (palette, dock, sidebar...) pass through to the shell.
    if (ctrl || e.altKey) for (const s of shortcuts) if (matches(e, s.keys)) return false;
    return true;
  }

  async function contextMenu(e: MouseEvent) {
    // Windows Terminal style: right click copies a selection, otherwise pastes.
    e.preventDefault();
    if (!xterm) return;
    if (xterm.hasSelection() && onselectionmenu) {
      onselectionmenu(e.clientX, e.clientY, xterm.getSelection());
      return;
    }
    if (xterm.hasSelection()) {
      navigator.clipboard?.writeText(xterm.getSelection()).catch(() => {});
      xterm.clearSelection();
      return;
    }
    try {
      const text = await navigator.clipboard.readText();
      if (text) xterm.paste(text);
    } catch {
      /* clipboard not allowed */
    }
  }

  function openLink(_e: MouseEvent, uri: string) {
    if (/^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?/i.test(uri)) openInBrowser(uri, chatId);
    else system.openExternal(uri).catch(() => window.open(uri, "_blank", "noopener"));
  }

  const refit = debounce(() => {
    if (!xterm || !fit || !host || host.clientWidth < 20 || host.clientHeight < 20) return;
    try {
      fit.fit();
    } catch {
      /* not rendered yet */
    }
  }, 50);

  onMount(() => {
    const s = app.settings?.terminal;
    const t = new Terminal({
      fontFamily: fontFamily(),
      fontSize: s?.font_size ?? 13,
      lineHeight: 1.25,
      letterSpacing: 0,
      scrollback: Math.min(Math.max(s?.scrollback ?? 2000, 500), 50000),
      cursorBlink: s?.cursor_blink ?? false,
      cursorStyle: "bar",
      cursorWidth: 2,
      cursorInactiveStyle: "outline",
      allowProposedApi: true,
      minimumContrastRatio: 4.5,
      drawBoldTextInBrightColors: false,
      fontWeightBold: "600",
      macOptionIsMeta: true,
      rightClickSelectsWord: false,
      smoothScrollDuration: 0,
      theme: readTheme(host),
    });
    xterm = t;
    // Behaviour checks read the buffer here (the WebGL renderer draws no DOM text).
    Object.defineProperty(host, "xterm", { value: t, configurable: true });
    fit = new FitAddon();
    search = new SearchAddon();
    t.loadAddon(fit);
    t.loadAddon(search);
    t.loadAddon(new Unicode11Addon());
    t.unicode.activeVersion = "11";
    t.loadAddon(new WebLinksAddon(openLink));
    t.attachCustomKeyEventHandler(keyHandler);
    t.onSelectionChange(() => {
      const sel = t.getSelection();
      if (sel) navigator.clipboard?.writeText(sel).catch(() => {});
    });
    t.onData((d) => {
      if (termId && !exited) termApi.write(termId, d).catch(() => {});
    });
    t.onResize(({ cols, rows }) => {
      if (termId && !exited) termApi.resize(termId, cols, rows).catch(() => {});
    });

    const ro = new ResizeObserver(() => refit.trigger());
    const offTheme = onThemeChange(() => {
      if (xterm) xterm.options.theme = readTheme(host);
    });

    (async () => {
      // Measure the cell with the real font, or the grid is off by a pixel per column.
      try {
        await document.fonts.load(`${s?.font_size ?? 13}px "Commit Mono"`);
      } catch {
        /* fallback font */
      }
      if (disposed) return;
      t.open(host);
      host.addEventListener("contextmenu", contextMenu);
      try {
        fit?.fit();
      } catch {
        /* hidden */
      }
      ro.observe(host);
      if (untrack(() => active)) {
        attachWebgl();
        t.focus();
      }
      try {
        const info = await termApi.open(
          { cwd, shell: shell ?? (app.settings?.terminal.shell || null), cols: t.cols, rows: t.rows, env: [] },
          (data) => write(data),
          (e) => {
            exited = true;
            xterm?.write(`\r\n\x1b[90m${exitWords(e.code)}. Press Restart to open a new shell.\x1b[0m\r\n`);
            onexit?.(e.code);
          },
        );
        if (disposed) {
          termApi.close(info.term_id).catch(() => {});
          return;
        }
        termId = info.term_id;
        if (unacked) {
          termApi.ack(info.term_id, unacked).catch(() => {});
          unacked = 0;
        }
        onstart?.(info);
      } catch (err) {
        onfail?.(err instanceof Error ? err.message : String(err));
      }
    })();

    return () => {
      disposed = true;
      ro.disconnect();
      offTheme();
      refit.cancel();
      host.removeEventListener("contextmenu", contextMenu);
      if (termId && !exited) termApi.close(termId).catch(() => {});
      detachWebgl();
      t.dispose();
      xterm = null;
    };
  });

  // WebGL and focus follow visibility.
  $effect(() => {
    if (!xterm) return;
    if (active) {
      attachWebgl();
      refit.trigger();
      queueMicrotask(() => xterm?.focus());
    } else {
      detachWebgl();
    }
  });

  // Font, size and blink follow the settings.
  $effect(() => {
    const s = app.settings?.terminal;
    if (!xterm || !s) return;
    xterm.options.fontFamily = fontFamily();
    xterm.options.fontSize = s.font_size;
    xterm.options.cursorBlink = s.cursor_blink;
    refit.trigger();
  });
</script>

<div class="pane" bind:this={host}></div>

<style>
  .pane {
    /* Token map for xterm. ANSI colors come from the semantic tokens; hues without a token are derived. */
    --term-bg: var(--bg-1);
    --term-fg: var(--text-1);
    --term-cursor: var(--accent);
    --term-selection: oklch(from var(--accent) l c h / 0.28);
    --term-selection-inactive: oklch(from var(--text-3) l c h / 0.22);
    --term-scroll: oklch(from var(--text-3) l c h / 0.28);
    --term-scroll-hover: oklch(from var(--text-3) l c h / 0.45);
    --ansi-black: var(--bg-4);
    --ansi-red: var(--danger);
    --ansi-green: var(--success);
    --ansi-yellow: var(--accent);
    --ansi-blue: var(--info);
    --ansi-magenta: oklch(from var(--info) l 0.13 320);
    --ansi-cyan: oklch(from var(--info) l 0.09 200);
    --ansi-white: var(--text-2);
    --ansi-bright-black: var(--text-3);
    --ansi-bright-red: oklch(from var(--danger) calc(l + 0.05) c h);
    --ansi-bright-green: oklch(from var(--success) calc(l + 0.05) c h);
    --ansi-bright-yellow: oklch(from var(--accent) calc(l + 0.05) c h);
    --ansi-bright-blue: oklch(from var(--info) calc(l + 0.05) c h);
    --ansi-bright-magenta: oklch(from var(--info) calc(l + 0.05) 0.13 320);
    --ansi-bright-cyan: oklch(from var(--info) calc(l + 0.05) 0.09 200);
    --ansi-bright-white: var(--text-1);
    position: absolute;
    inset: 0;
    padding: var(--s-3) 0 var(--s-2) var(--s-4);
    background: var(--term-bg);
    user-select: text;
  }
  :global(:root[data-theme="light"]) .pane {
    --ansi-bright-red: oklch(from var(--danger) calc(l - 0.05) c h);
    --ansi-bright-green: oklch(from var(--success) calc(l - 0.05) c h);
    --ansi-bright-yellow: oklch(from var(--accent) calc(l - 0.05) c h);
    --ansi-bright-blue: oklch(from var(--info) calc(l - 0.05) c h);
    --ansi-bright-magenta: oklch(from var(--info) calc(l - 0.05) 0.13 320);
    --ansi-bright-cyan: oklch(from var(--info) calc(l - 0.05) 0.09 200);
    --ansi-black: var(--text-1);
    --ansi-white: var(--bg-4);
    --ansi-bright-white: var(--bg-0);
  }
  .pane :global(.xterm) { height: 100%; }
  .pane :global(.xterm-viewport) { background: transparent !important; }
  .pane :global(.xterm .xterm-scrollable-element > .scrollbar.vertical) { width: 10px !important; }
  .pane :global(.xterm:focus), .pane :global(.xterm-helper-textarea:focus) { outline: none; box-shadow: none; }
</style>
