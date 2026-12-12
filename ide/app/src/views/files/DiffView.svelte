<!-- A diff on @codemirror/merge, split or unified (U toggles), word level highlights, unchanged regions
     collapsed. Scroll position and collapsed state are remembered per file; the split or unified choice is
     remembered for all diffs. Two sources:
       - `path` (+ `staged`): the working or staged changes of a project file, full file context when possible;
       - `diff`: any unified diff string, for example an episode changeset (hunks only). Reusable by other views:
         `import { DiffView } from "../files"`. -->
<script module lang="ts">
  const memory = new Map<string, { scroll: number; collapsed: boolean }>();
  export interface LineComment {
    side: "a" | "b";
    line: number;
    code: string;
    text: string;
  }
  /** Comments not sent yet, per diff, so they survive tab switches. */
  const commentMemory = new Map<string, LineComment[]>();
  const MODE_KEY = "longhaul.diff.mode";
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { EditorView, lineNumbers, gutter, GutterMarker } from "@codemirror/view";
  import { tick } from "svelte";
  import { toast } from "../../lib/ui";
  import MessageSquarePlus from "@lucide/svelte/icons/message-square-plus";
  import X from "@lucide/svelte/icons/x";
  import { composerBridge } from "./bridge.svelte";
  import { EditorState, type Extension } from "@codemirror/state";
  import { MergeView, unifiedMergeView } from "@codemirror/merge";
  import { fs, git } from "../../lib/ipc/api";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState, Skeleton } from "../../lib/ui";
  import Columns2 from "@lucide/svelte/icons/columns-2";
  import Rows2 from "@lucide/svelte/icons/rows-2";
  import FoldVertical from "@lucide/svelte/icons/fold-vertical";
  import FileCode from "@lucide/svelte/icons/file-code";
  import { baseExtensions, languageFor } from "./cm";
  import { diffStats, hunkDocs, parseUnifiedDiff, reverseApply, type FileDiff } from "./files.logic";

  interface Props {
    /** A unified diff string. When set, `path` picks the file inside it (default: the first). */
    diff?: string;
    path?: string;
    staged?: boolean;
    /** Project folder for `path` lookups (defaults to the open project). */
    root?: string;
    /** Shows an "Open file" button. */
    onopen?: (path: string) => void;
    /** Chat that line comments go to (its composer). Undefined: the active chat. */
    chatId?: string;
  }
  let { diff, path = "", staged = false, root, onopen, chatId }: Props = $props();

  // ---- line comments: "+" in a gutter, a draft box, a tray, "Send to agent" ----
  let comments = $state<LineComment[]>([]);
  let draft = $state<{ side: "a" | "b"; line: number; code: string; text: string } | null>(null);
  let draftEl: HTMLTextAreaElement | undefined = $state();

  class PlusMarker extends GutterMarker {
    spacer: boolean;
    constructor(spacer = false) {
      super();
      this.spacer = spacer;
    }
    toDOM() {
      const el = document.createElement("span");
      el.className = "cm-cmt-plus";
      el.textContent = "+";
      el.title = "Comment on this line";
      if (!this.spacer) el.dataset.testid = "diff-comment-add";
      return el;
    }
  }
  const plus = new PlusMarker();
  const spacer = new PlusMarker(true);
  function commentGutter(side: "a" | "b") {
    return gutter({
      class: "cm-cmt-gutter",
      lineMarker: () => plus,
      initialSpacer: () => spacer,
      domEventHandlers: {
        mousedown(view, line) {
          const l = view.state.doc.lineAt(line.from);
          startComment(side, l.number, l.text);
          return true;
        },
      },
    });
  }
  async function startComment(side: "a" | "b", line: number, code: string) {
    draft = { side, line, code: code.trim(), text: "" };
    await tick();
    draftEl?.focus();
  }
  function addDraft(): boolean {
    if (!draft || !draft.text.trim()) return false;
    comments = [...comments, { side: draft.side, line: draft.line, code: draft.code, text: draft.text.trim() }];
    draft = null;
    return true;
  }
  function where(c: LineComment): string {
    const file = fd?.newPath ?? path;
    const at = docs?.full ? `${file}:${c.line}` : `${file}`;
    return `${at}${c.side === "a" ? " (before the change)" : ""}${c.code ? ` \`${c.code.slice(0, 80)}\`` : ""}`;
  }
  function sendComments() {
    addDraft();
    if (!comments.length) return;
    const body = comments.map((c) => `- ${where(c)}: ${c.text}`).join("\n");
    composerBridge.insert(`Comments on the diff:\n\n${body}`, chatId);
    toast({ kind: "success", title: `Sent ${comments.length} ${comments.length === 1 ? "comment" : "comments"} to the chat`, description: "They are in the message box, ready to send." });
    comments = [];
  }

  let host: HTMLDivElement;
  let mode = $state<"split" | "unified">(readMode());
  let collapsed = $state(true);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let fd = $state.raw<FileDiff | null>(null);
  let docs = $state.raw<{ a: string; b: string; full: boolean } | null>(null);
  let merge: MergeView | null = null;
  let unified: EditorView | null = null;
  let scroller: HTMLElement | null = null;
  let mounted = false;
  let width = $state(0);
  /** Below 560 px a side by side diff is unreadable: show one column, keep the remembered choice. */
  const narrow = $derived(width > 0 && width < 560);
  const effMode = $derived(narrow ? "unified" : mode);

  const key = $derived(`${diff ? "str" : staged ? "index" : "work"}:${path || "first"}`);
  const stats = $derived(fd ? diffStats(fd) : { added: 0, removed: 0 });
  const name = $derived(fd?.newPath ?? path);

  function readMode(): "split" | "unified" {
    try {
      return localStorage.getItem(MODE_KEY) === "unified" ? "unified" : "split";
    } catch {
      return "split";
    }
  }
  function setMode(m: "split" | "unified") {
    mode = m;
    try {
      localStorage.setItem(MODE_KEY, m);
    } catch {
      /* storage blocked */
    }
  }

  async function load() {
    loading = true;
    error = null;
    try {
      const base = root ?? app.cwd;
      const text = diff ?? (await git.diff(base, path ? `${base}/${path}` : undefined, staged));
      const all = parseUnifiedDiff(text);
      const f = (path ? all.find((x) => x.newPath === path || x.oldPath === path) : all[0]) ?? null;
      fd = f;
      if (!f || (!f.hunks.length && !f.binary)) {
        docs = null;
        return;
      }
      if (f.isNew) {
        docs = { a: "", b: hunkDocs(f).b, full: true };
      } else if (!diff && !f.isDeleted) {
        const cur = await fs.read(`${base}/${f.newPath}`).catch(() => null);
        const old = cur?.text != null ? reverseApply(cur.text, f) : null;
        docs = old !== null && cur?.text != null ? { a: old, b: cur.text, full: true } : { ...hunkDocs(f), full: false };
      } else {
        docs = { ...hunkDocs(f), full: false };
      }
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  function remember() {
    if (scroller) memory.set(untrack(() => key), { scroll: scroller.scrollTop, collapsed: untrack(() => collapsed) });
  }

  function destroy() {
    remember();
    scroller?.removeEventListener("scroll", remember);
    merge?.destroy();
    unified?.destroy();
    merge = null;
    unified = null;
    scroller = null;
  }

  async function render() {
    destroy();
    if (!host || !docs) return;
    const d = docs;
    const lang = await languageFor((fd?.newPath ?? path).split("/").pop() ?? "");
    if (d !== docs) return;
    const ext: Extension[] = [
      ...baseExtensions(),
      lineNumbers(),
      // Read only but focusable: the text can be selected and copied, and the scroller is keyboard reachable.
      EditorState.readOnly.of(true),
      lang ?? [],
      EditorView.theme({
        ".cm-cmt-gutter .cm-gutterElement": { width: "16px", padding: "0", display: "flex", justifyContent: "center", cursor: "pointer" },
        ".cm-cmt-plus": { opacity: "0", width: "14px", height: "14px", lineHeight: "13px", textAlign: "center", borderRadius: "3px", background: "var(--accent)", color: "var(--accent-ink)", fontWeight: "700", fontSize: "12px" },
        ".cm-cmt-gutter .cm-gutterElement:hover .cm-cmt-plus, .cm-activeLineGutter .cm-cmt-plus": { opacity: "1" },
      }),
    ];
    const collapse = collapsed && d.full ? { margin: 3, minSize: 6 } : undefined;
    if (effMode === "split") {
      merge = new MergeView({
        a: { doc: d.a, extensions: [...ext, commentGutter("a"), EditorView.contentAttributes.of({ "aria-label": `${name} before` })] },
        b: { doc: d.b, extensions: [...ext, commentGutter("b"), EditorView.contentAttributes.of({ "aria-label": `${name} after` })] },
        parent: host,
        highlightChanges: true,
        gutter: true,
        collapseUnchanged: collapse,
      });
      scroller = merge.dom;
    } else {
      unified = new EditorView({
        parent: host,
        doc: d.b,
        extensions: [
          ...ext,
          commentGutter("b"),
          unifiedMergeView({ original: d.a, highlightChanges: true, gutter: true, mergeControls: false, syntaxHighlightDeletions: true, collapseUnchanged: collapse }),
          EditorView.contentAttributes.of({ "aria-label": `${name} changes` }),
        ],
      });
      scroller = unified.scrollDOM;
    }
    // Keyboard users can scroll the diff (the editors are read only).
    if (scroller) {
      scroller.tabIndex = 0;
      scroller.setAttribute("aria-label", `Changes in ${name}`);
    }
    const mem = memory.get(key);
    const el = scroller;
    requestAnimationFrame(() => {
      if (mem && el === scroller) el.scrollTop = mem.scroll;
      el?.addEventListener("scroll", remember, { passive: true });
    });
  }

  onMount(() => {
    mounted = true;
    return () => {
      mounted = false;
      destroy();
    };
  });

  // Reload when the source changes; restore the collapsed choice of this file first.
  $effect(() => {
    void diff;
    void path;
    void staged;
    void (root ?? app.cwd);
    const k = key;
    untrack(() => {
      comments = commentMemory.get(k) ?? [];
      collapsed = memory.get(k)?.collapsed ?? true;
      load();
    });
  });

  // Rebuild the editors when the docs, the mode or the collapsing change.
  $effect(() => {
    void docs;
    void effMode;
    void collapsed;
    if (!mounted && !host) return;
    untrack(() => render());
  });

  $effect(() => {
    const list = $state.snapshot(comments);
    untrack(() => commentMemory.set(key, list));
  });

  function keydown(e: KeyboardEvent) {
    if ((e.target as Element | null)?.closest?.("textarea, input")) return;
    if ((e.key === "u" || e.key === "U") && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      setMode(mode === "split" ? "unified" : "split");
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="diff" aria-label="Changes in {name}" data-testid="diff-view" onkeydown={keydown} bind:clientWidth={width}>
  <header>
    <span class="title mono" title={name}>{name}</span>
    {#if staged && !diff}<span class="tag">staged</span>{/if}
    {#if fd}
      <span class="stats mono" aria-label="{stats.added} lines added, {stats.removed} removed"><span class="add">+{stats.added}</span> <span class="del">−{stats.removed}</span></span>
    {/if}
    <span class="grow"></span>
    {#if docs?.full}
      <button type="button" class="tog" aria-pressed={collapsed} title="Hide unchanged lines" onclick={() => { collapsed = !collapsed; memory.set(key, { scroll: scroller?.scrollTop ?? 0, collapsed }); }}>
        <FoldVertical size={13} aria-hidden="true" /><span class="lbl">Unchanged hidden</span>
      </button>
    {/if}
    <div class="seg" role="group" aria-label="Diff layout">
      <button type="button" class:on={effMode === "split"} aria-pressed={effMode === "split"} disabled={narrow} title={narrow ? "Too narrow for side by side" : "Side by side (U)"} onclick={() => setMode("split")}><Columns2 size={13} aria-hidden="true" /><span class="lbl">Split</span></button>
      <button type="button" class:on={effMode === "unified"} aria-pressed={effMode === "unified"} title="One column (U)" onclick={() => setMode("unified")}><Rows2 size={13} aria-hidden="true" /><span class="lbl">Unified</span></button>
    </div>
    {#if onopen && name && !fd?.isDeleted}
      <Button size="sm" variant="ghost" onclick={() => onopen?.(name)}>{#snippet icon()}<FileCode size={13} />{/snippet}Open file</Button>
    {/if}
  </header>
  {#if effMode === "split" && docs}
    <div class="sides" aria-hidden="true"><span>Before</span><span>After</span></div>
  {/if}
  {#if draft}
    <div class="draft" role="group" aria-label="New comment">
      <div class="draft-head"><MessageSquarePlus size={13} aria-hidden="true" /><span>Line {draft.line}{draft.side === "a" ? " before the change" : ""}</span>{#if draft.code}<code>{draft.code.slice(0, 60)}</code>{/if}</div>
      <textarea
        bind:this={draftEl}
        bind:value={draft.text}
        rows="2"
        placeholder="What should the agent change here?"
        aria-label="Comment"
        data-testid="diff-comment-input"
        onkeydown={(e) => {
          if (e.key === "Escape") { e.preventDefault(); draft = null; }
          else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); sendComments(); }
          else if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); addDraft(); }
        }}
      ></textarea>
      <div class="draft-acts">
        <span class="hint">Enter adds, Ctrl+Enter sends all</span>
        <Button size="sm" variant="ghost" onclick={() => (draft = null)}>Cancel</Button>
        <Button size="sm" onclick={addDraft} disabled={!draft.text.trim()}>Add comment</Button>
      </div>
    </div>
  {/if}
  <div class="host" bind:this={host} hidden={loading || !!error || !docs}></div>
  {#if comments.length}
    <div class="tray" data-testid="diff-comments">
      <ul>
        {#each comments as c, i (i)}
          <li><span class="loc">{docs?.full ? `Line ${c.line}` : "Near"}{c.side === "a" ? ", before" : ""}</span><span class="txt">{c.text}</span>
            <button type="button" class="rm" aria-label="Remove comment" onclick={() => (comments = comments.filter((_, j) => j !== i))}><X size={12} /></button></li>
        {/each}
      </ul>
      <Button size="sm" variant="primary" onclick={sendComments} data-testid="diff-comments-send" title="Ctrl+Enter">Send {comments.length} to agent</Button>
    </div>
  {/if}
  {#if loading}
    <div class="pad"><Skeleton lines={8} /></div>
  {:else if error}
    <EmptyState compact tone="error" title="The changes could not be loaded" body={error}>
      {#snippet actions()}<Button onclick={load}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !docs}
    <EmptyState compact title={fd?.binary ? "Binary file changed" : "No changes in this file"} body={fd?.binary ? "There is no text to compare." : "It matches the last commit."} />
  {/if}
</section>

<style>
  .diff {
    --syn-keyword: oklch(from var(--info) l 0.11 300);
    --syn-string: var(--success);
    --syn-number: var(--warn);
    /* text-2, not text-3: comments sit on the tinted added and removed lines too, and must stay readable there (axe). */
    --syn-comment: var(--text-2);
    --syn-type: var(--info);
    --syn-function: var(--accent);
    --syn-property: var(--text-1);
    --syn-tag: var(--danger);
    --syn-punct: var(--text-2);
    container: diffpane / inline-size;
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    user-select: text;
  }
  :global([data-theme="light"]) .diff {
    --syn-comment: oklch(from var(--text-3) calc(l - 0.08) c h);
    --syn-function: oklch(from var(--accent) calc(l - 0.12) c h);
  }
  header { display: flex; align-items: center; gap: var(--s-3); height: 34px; padding: 0 var(--s-3) 0 var(--s-4); border-bottom: 1px solid var(--border-subtle); flex: none; min-width: 0; }
  .mono { font-family: var(--font-mono); font-size: var(--fs-12); }
  .title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-1); }
  .tag { font-size: var(--fs-11); color: var(--text-2); background: var(--bg-3); border-radius: var(--radius-xs); padding: 0 var(--s-1); }
  .stats { white-space: nowrap; }
  .add { color: var(--success); }
  .del { color: var(--danger); }
  .grow { flex: 1; }
  .seg button:disabled { opacity: 0.5; cursor: default; }
  @container diffpane (max-width: 480px) {
    .lbl { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  }
  .tog, .seg button {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: calc(var(--control-height) - 6px);
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-3);
    font: inherit;
    font-size: var(--fs-12);
    white-space: nowrap;
    cursor: pointer;
  }
  .tog:hover, .seg button:hover { color: var(--text-1); }
  .tog[aria-pressed="true"] { color: var(--text-1); background: var(--bg-3); }
  .seg { display: flex; gap: var(--s-0); padding: var(--s-0); border-radius: var(--radius-sm); background: var(--bg-2); }
  .seg button.on { background: var(--bg-4); color: var(--text-1); }
  .sides { display: grid; grid-template-columns: 1fr 1fr; flex: none; font-size: var(--fs-11); color: var(--text-3); border-bottom: 1px solid var(--border-subtle); }
  .sides span { padding: var(--s-1) var(--s-4); }
  .sides span + span { border-left: 1px solid var(--border-subtle); }
  .host { flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: hidden; }
  .host[hidden] { display: none; }
  .host :global(.cm-mergeView) { flex: 1; min-height: 0; overflow-y: auto; }
  .host :global(.cm-mergeViewEditors) { min-height: 100%; }
  .host :global(.cm-mergeViewEditor + .cm-mergeViewEditor) { border-left: 1px solid var(--border-subtle); }
  .host > :global(.cm-editor) { flex: 1; min-height: 0; }
  .host :global(.cm-editor) { background: var(--bg-1); }
  .host :global(.cm-gutters) { background: var(--bg-1); }
  .pad { padding: var(--s-6); }
  .draft { flex: none; display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3) var(--s-4); border-bottom: 1px solid var(--border-subtle); background: var(--bg-2); }
  .draft-head { display: flex; align-items: center; gap: var(--s-2); color: var(--text-2); font-size: var(--fs-12); min-width: 0; }
  .draft-head code { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .draft textarea { resize: none; padding: var(--s-2) var(--s-3); border: 1px solid var(--border-control); border-radius: var(--radius-sm); background: var(--bg-0); color: var(--text-1); font: inherit; outline: none; }
  .draft textarea:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .draft-acts { display: flex; align-items: center; gap: var(--s-2); justify-content: flex-end; }
  .hint { flex: 1; color: var(--text-3); font-size: var(--fs-11); }
  .tray { flex: none; display: flex; align-items: flex-end; gap: var(--s-3); padding: var(--s-2) var(--s-3) var(--s-2) var(--s-4); border-top: 1px solid var(--border-subtle); background: var(--bg-2); max-height: 30%; }
  .tray ul { flex: 1; min-width: 0; list-style: none; margin: 0; padding: 0; overflow: auto; max-height: 120px; }
  .tray li { display: flex; align-items: baseline; gap: var(--s-2); padding: var(--s-1) 0; font-size: var(--fs-12); }
  .loc { flex: none; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .txt { flex: 1; min-width: 0; color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rm { display: inline-flex; padding: 2px; border: 0; border-radius: var(--radius-xs); background: transparent; color: var(--text-3); cursor: pointer; }
  .rm:hover { color: var(--text-1); background: var(--bg-4); }
</style>
