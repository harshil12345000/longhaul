<!-- Streaming markdown. Settled blocks are parsed once and never touched again; only the open tail re-parses
     when new text arrives (at most once per frame, because the store flushes once per frame). -->
<script lang="ts">
  import { system } from "../../lib/ipc/api";
  import { toast } from "../../lib/ui";
  import { splitBlocks } from "./chat.logic";
  import { renderMarkdown } from "./markdown";

  let { text, streaming = false }: { text: string; streaming?: boolean } = $props();

  // Not reactive on purpose: a cache that survives between derivations of the same message.
  const cache = { src: "", end: 0, n: 0, blocks: [] as Array<{ key: number; html: string }> };

  const view = $derived.by(() => {
    const t = text;
    if (cache.end > t.length || !t.startsWith(cache.src.slice(0, cache.end))) {
      cache.end = 0;
      cache.blocks = [];
    }
    const r = splitBlocks(t, cache.end);
    if (r.blocks.length) {
      cache.blocks = [...cache.blocks, ...r.blocks.map((b) => ({ key: cache.n++, html: renderMarkdown(b) }))];
      cache.end = r.end;
    }
    cache.src = t;
    const tail = t.slice(cache.end);
    return { blocks: cache.blocks, tail: tail.trim() ? renderMarkdown(tail) : "" };
  });

  function onclick(e: MouseEvent) {
    const el = e.target as HTMLElement;
    const copy = el.closest<HTMLButtonElement>("[data-copy]");
    if (copy) {
      const code = copy.closest(".md-code")?.querySelector("code")?.textContent ?? "";
      navigator.clipboard?.writeText(code).then(
        () => {
          copy.textContent = "Copied";
          setTimeout(() => (copy.textContent = "Copy"), 1200);
        },
        () => toast({ kind: "danger", title: "Could not copy", description: "The clipboard is not available here." }),
      );
      return;
    }
    const a = el.closest<HTMLAnchorElement>("a[data-external]");
    if (a) {
      e.preventDefault();
      system.openExternal(a.href).catch(() => toast({ kind: "danger", title: "Could not open the link", description: a.href }));
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (delegated to the buttons and links inside) -->
<div class="md" class:streaming {onclick}>
  {#each view.blocks as b (b.key)}{@html b.html}{/each}{@html view.tail}
</div>

<style>
  .md { color: var(--text-1); line-height: var(--lh-prose); font-size: var(--fs-14); overflow-wrap: anywhere; user-select: text; min-width: 0; }
  .md :global(> :first-child) { margin-top: 0; }
  .md :global(> :last-child) { margin-bottom: 0; }
  .md :global(p) { margin: 0 0 var(--s-4); text-wrap: pretty; }
  .md :global(h1), .md :global(h2), .md :global(h3), .md :global(h4) {
    margin: var(--s-6) 0 var(--s-3); line-height: var(--lh-tight); letter-spacing: var(--tracking-display); font-weight: var(--w-strong); color: var(--text-1);
  }
  .md :global(h1) { font-size: var(--fs-20); }
  .md :global(h2) { font-size: var(--fs-16); }
  .md :global(h3), .md :global(h4) { font-size: var(--fs-14); }
  .md :global(ul), .md :global(ol) { margin: 0 0 var(--s-4); padding-left: var(--s-6); }
  .md :global(li) { margin: var(--s-1) 0; }
  .md :global(li::marker) { color: var(--text-3); }
  .md :global(strong) { font-weight: var(--w-strong); }
  .md :global(a) { color: var(--accent); text-decoration: underline; text-decoration-color: var(--accent-wash); text-underline-offset: 2px; }
  .md :global(a:hover) { text-decoration-color: var(--accent); }
  .md :global(a:focus-visible) { outline: 0; box-shadow: var(--focus-ring); border-radius: 2px; }
  .md :global(blockquote) { margin: 0 0 var(--s-4); padding-left: var(--s-4); border-left: 2px solid var(--border-strong); color: var(--text-2); }
  .md :global(hr) { border: 0; border-top: 1px solid var(--border-subtle); margin: var(--s-6) 0; }
  .md :global(:not(pre) > code) {
    font-family: var(--font-mono); font-size: 0.88em; padding: 1px var(--s-1); border-radius: var(--radius-xs);
    background: var(--bg-3); color: var(--text-1); border: 1px solid var(--border-subtle);
  }
  .md :global(.md-code) { margin: 0 0 var(--s-4); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-0); overflow: hidden; }
  .md :global(.md-code-head) {
    display: flex; align-items: center; justify-content: space-between; height: 28px; padding: 0 var(--s-1) 0 var(--s-4);
    border-bottom: 1px solid var(--border-subtle); background: var(--bg-2);
  }
  .md :global(.md-lang) { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .md :global(.md-copy) {
    height: 22px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer;
  }
  .md :global(.md-copy:hover) { background: var(--bg-3); color: var(--text-1); }
  .md :global(.md-copy:focus-visible) { outline: 0; box-shadow: var(--focus-ring); }
  .md :global(pre) { margin: 0; padding: var(--s-4); overflow-x: auto; font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-code); color: var(--text-1); }
  .md :global(pre:focus-visible), .md :global(.md-table:focus-visible) { outline: 0; box-shadow: inset 0 0 0 2px var(--accent); }
  .md :global(.md-table) { margin: 0 0 var(--s-4); overflow-x: auto; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); }
  .md :global(table) { border-collapse: collapse; width: 100%; font-size: var(--fs-13); }
  .md :global(th), .md :global(td) { padding: var(--s-2) var(--s-4); text-align: left; border-bottom: 1px solid var(--border-subtle); vertical-align: top; }
  .md :global(tr:last-child td) { border-bottom: 0; }
  .md :global(th) { font-weight: var(--w-strong); color: var(--text-2); background: var(--bg-2); font-size: var(--fs-12); }
  .md :global(.md-img) { color: var(--text-3); font-style: italic; }
  .md :global(.md-task) { display: inline-block; width: 12px; height: 12px; border: 1px solid var(--border-control); border-radius: 3px; vertical-align: -1px; font-size: 10px; line-height: 10px; text-align: center; }
  .md :global(.md-task.done) { background: var(--success); border-color: var(--success); color: var(--bg-0); }
  /* The caret: a static 2 px brass bar after the last thing written. */
  .md.streaming :global(> :last-child::after) {
    content: ""; display: inline-block; width: 2px; height: 1.05em; margin-left: 2px; vertical-align: -0.15em; background: var(--accent);
  }
  .md.streaming :global(> .md-code:last-child::after), .md.streaming :global(> .md-table:last-child::after) { display: none; }
</style>
