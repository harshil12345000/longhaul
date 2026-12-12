<!-- The code editor: one CodeMirror view, one EditorState per open file (so undo survives tab switches).
     Language loads lazily; tab size, wrap, line numbers and font size follow the settings. Ctrl+S saves. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { EditorView, keymap } from "@codemirror/view";
  import { EditorState } from "@codemirror/state";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState } from "../../lib/ui";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { files } from "./files.svelte";
  import { Prefs, editorExtensions, languageFor, type EditorPrefs } from "./cm";
  import { canShowImage } from "./files.logic";
  import { call } from "../../lib/ipc/index";

  let { path }: { path: string } = $props();

  let host: HTMLDivElement;
  let view: EditorView | null = null;
  const prefs = new Prefs();
  const states = new Map<string, EditorState>();
  const loadedVersion = new Map<string, number>();
  let shownPath = "";
  let cursor = $state({ line: 1, col: 1 });

  const editorPrefs = (): EditorPrefs => {
    const e = app.settings?.editor;
    return { tabSize: e?.tab_size ?? 2, wrap: e?.word_wrap ?? false, lineNumbers: e?.line_numbers ?? true };
  };

  const doc = $derived(files.reloads[path] !== undefined ? files.docs.get(path) : undefined);
  const error = $derived(files.docErrors[path]);
  const conflict = $derived(files.conflicts.has(path));
  const readOnly = $derived(Boolean(doc?.truncated));

  // Pictures show as a picture (read through the project guarded `chat_image`, as a data URL).
  let image = $state<{ state: "none" | "loading" | "ok" | "error"; src: string; meta: string; for: string }>({ state: "none", src: "", meta: "", for: "" });
  $effect(() => {
    const p = path;
    const want = Boolean(doc?.binary) && canShowImage(p);
    const version = files.reloads[p] ?? 0;
    if (!want) {
      image = { state: "none", src: "", meta: "", for: "" };
      return;
    }
    const key = `${p}#${version}`;
    if (untrack(() => image.for) === key) return;
    image = { state: "loading", src: "", meta: "", for: key };
    call<{ data_url: string; bytes: number }>("chat_image", { root: files.root, path: files.abs(p) }).then(
      (r) => { if (image.for === key) image = { state: "ok", src: r.data_url, meta: r.bytes < 1024 ? `${r.bytes} B` : `${Math.round(r.bytes / 1024)} KB`, for: key }; },
      (e) => { if (image.for === key) image = { state: "error", src: "", meta: e instanceof Error ? e.message : String(e), for: key }; },
    );
  });

  function makeState(p: string, text: string): EditorState {
    const s = EditorState.create({
      doc: text,
      extensions: [
        keymap.of([{ key: "Mod-s", preventDefault: true, run: () => (save(), true) }]),
        ...editorExtensions(),
        ...prefs.initial(editorPrefs()),
        EditorState.readOnly.of(Boolean(files.docs.get(p)?.truncated)),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) {
            const d = files.docs.get(p);
            if (d) {
              d.text = u.state.doc.toString();
              files.markDirty(p, d.text !== d.saved);
            }
          }
          if (u.selectionSet || u.docChanged) {
            const head = u.state.selection.main.head;
            const line = u.state.doc.lineAt(head);
            cursor = { line: line.number, col: head - line.from + 1 };
          }
        }),
        EditorView.contentAttributes.of({ "aria-label": `Editor for ${p}` }),
      ],
    });
    languageFor(p.split("/").pop() ?? p).then((lang) => {
      if (!lang || !view) return;
      if (shownPath === p) view.dispatch({ effects: prefs.lang.reconfigure(lang) });
      else {
        const cached = states.get(p);
        if (cached) states.set(p, cached.update({ effects: prefs.lang.reconfigure(lang) }).state);
      }
    });
    return s;
  }

  function save() {
    if (shownPath) files.save(shownPath);
  }

  /** Shows `p`, keeping the state of the file shown before. */
  function show(p: string) {
    if (!view) return;
    const d = files.docs.get(p);
    if (!d) return;
    if (shownPath && shownPath !== p) states.set(shownPath, view.state);
    const version = files.reloads[p] ?? 0;
    let s = states.get(p);
    if (!s || loadedVersion.get(p) !== version) {
      s = makeState(p, d.text);
      loadedVersion.set(p, version);
    }
    shownPath = p;
    view.setState(s);
    view.dispatch({ effects: prefs.effects(editorPrefs()) });
    const head = s.selection.main.head;
    const line = s.doc.lineAt(head);
    cursor = { line: line.number, col: head - line.from + 1 };
  }

  onMount(() => {
    view = new EditorView({ parent: host, state: EditorState.create({ doc: "" }) });
    return () => {
      view?.destroy();
      view = null;
    };
  });

  // Swap documents when the tab or the disk version changes.
  $effect(() => {
    const p = path;
    void files.reloads[p];
    if (!doc) return;
    untrack(() => show(p));
  });

  // Jump to a search hit.
  $effect(() => {
    const g = files.goto;
    void files.reloads[path];
    if (!g || g.path !== path || !view || shownPath !== path) return;
    untrack(() => {
      if (!view) return;
      const line = view.state.doc.line(Math.min(Math.max(1, g.line), view.state.doc.lines));
      const pos = Math.min(line.from + Math.max(0, g.column - 1), line.to);
      view.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: "center" }) });
      view.focus();
      files.goto = null;
    });
  });

  // Forget closed files.
  $effect(() => {
    const open = new Set(files.tabs.filter((t) => t.kind === "file").map((t) => t.path));
    for (const p of [...states.keys()]) if (!open.has(p)) {
      states.delete(p);
      loadedVersion.delete(p);
    }
  });

  // Settings.
  $effect(() => {
    const p = editorPrefs();
    if (view && shownPath) untrack(() => view?.dispatch({ effects: prefs.effects(p) }));
  });

  const fontSize = $derived(`${app.settings?.editor.font_size ?? 13}px`);
  export function focus() {
    view?.focus();
  }
  export function position() {
    return cursor;
  }
</script>

<div class="editor" data-testid="editor" style:--cm-font-size={fontSize}>
  {#if conflict}
    <div class="banner" role="alert">
      <TriangleAlert size={14} aria-hidden="true" />
      <span>This file changed on disk while you had unsaved edits.</span>
      <Button size="sm" variant="primary" onclick={() => files.reload(path)}>Load the disk version</Button>
      <Button size="sm" variant="ghost" onclick={() => files.dropConflict(path)}>Keep mine</Button>
    </div>
  {/if}
  {#if readOnly}
    <div class="banner info" role="status"><span>Only the first 2 MB of this file are shown, so editing is off.</span></div>
  {/if}
  <div class="cm" bind:this={host} hidden={Boolean(error) || Boolean(doc?.binary) || !doc}></div>
  {#if error}
    <EmptyState compact tone="error" title="This file could not be opened" body={error}>
      {#snippet actions()}<Button onclick={() => files.readDoc(path)}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if doc?.binary && image.state === "ok"}
    <div class="image" data-testid="editor-image"><img src={image.src} alt={path} /><span class="meta">{image.meta}</span></div>
  {:else if doc?.binary && image.state === "loading"}
    <div class="image"></div>
  {:else if doc?.binary}
    <EmptyState compact title="This is a binary file" body={image.state === "error" ? image.meta : "Longhaul shows text files and pictures. Open it with another app to see it."} />
  {/if}
  <div class="status" aria-live="off" hidden={Boolean(doc?.binary)}>
    <span>Ln {cursor.line}, Col {cursor.col}</span>
    <span>Spaces: {app.settings?.editor.tab_size ?? 2}</span>
    <span>UTF-8</span>
  </div>
</div>

<style>
  .editor { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; background: var(--bg-1); user-select: text; }
  .editor {
    --syn-keyword: oklch(from var(--info) l 0.11 300);
    --syn-string: var(--success);
    --syn-number: var(--warn);
    --syn-comment: var(--text-3);
    --syn-type: var(--info);
    --syn-function: var(--accent);
    --syn-property: var(--text-1);
    --syn-tag: var(--danger);
    --syn-punct: var(--text-2);
  }
  :global([data-theme="light"]) .editor { --syn-comment: oklch(from var(--text-3) calc(l - 0.06) c h); }
  .cm { flex: 1; min-height: 0; overflow: hidden; }
  .cm[hidden] { display: none; }
  .image { flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--s-3); padding: var(--s-6); overflow: auto;
    background-color: var(--bg-0); background-image: conic-gradient(var(--bg-2) 25%, transparent 0 50%, var(--bg-2) 0 75%, transparent 0); background-size: 16px 16px; }
  .image img { max-width: 100%; max-height: 100%; object-fit: contain; image-rendering: auto; box-shadow: 0 0 0 1px var(--border-subtle); }
  .status[hidden] { display: none; }
  .image .meta { color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .cm :global(.cm-editor) { height: 100%; }
  .banner { display: flex; align-items: center; gap: var(--s-3); padding: var(--s-2) var(--s-4); background: oklch(from var(--warn) l c h / 0.12); color: var(--text-1); border-bottom: 1px solid var(--border-subtle); font-size: var(--fs-12); flex: none; }
  .banner :global(svg) { color: var(--warn); flex: none; }
  .banner span { flex: 1; }
  .banner.info { background: oklch(from var(--info) l c h / 0.10); }
  .status { position: absolute; right: var(--s-4); bottom: var(--s-2); display: flex; gap: var(--s-4); padding: 2px var(--s-2); border-radius: var(--radius-xs); background: var(--bg-2); color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); pointer-events: none; z-index: 2; }
</style>
