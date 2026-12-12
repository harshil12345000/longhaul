<!-- The reference board: drop or paste screenshots, paste web addresses. Each is marked "like this" or "not this"
     with a short note, so agents know what you mean by the vibe. -->
<script lang="ts">
  import { Button, IconButton, Input } from "../../lib/ui";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import Globe from "@lucide/svelte/icons/globe";
  import ThumbsUp from "@lucide/svelte/icons/thumbs-up";
  import ThumbsDown from "@lucide/svelte/icons/thumbs-down";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { studio } from "./brief.svelte";
  import { newId, urlReference, type Reference } from "./style.logic";

  const refs = $derived(studio.doc?.references ?? []);
  let url = $state("");
  let bad = $state(false);
  let over = $state(false);
  let fileInput: HTMLInputElement | undefined = $state();

  function addUrl() {
    const r = urlReference(url);
    if (!r) { bad = true; return; }
    studio.addReference(r);
    url = "";
    bad = false;
  }
  function readFiles(files: FileList | File[] | null | undefined) {
    for (const f of Array.from(files ?? [])) {
      if (!f.type.startsWith("image/") || f.size > 8 * 1024 * 1024) continue;
      const rd = new FileReader();
      rd.onload = () => studio.addReference({ id: newId("r"), kind: "image", src: String(rd.result), title: f.name.replace(/\.[a-z0-9]+$/i, ""), verdict: "like", note: "" });
      rd.readAsDataURL(f);
    }
  }
  function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    readFiles(e.dataTransfer?.files);
    const text = e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text/plain");
    if (text && !e.dataTransfer?.files.length) { url = text; addUrl(); }
  }
  function paste(e: ClipboardEvent) {
    const files = Array.from(e.clipboardData?.files ?? []);
    if (files.length) { e.preventDefault(); readFiles(files); }
  }
  const setNote = (r: Reference, note: string) => studio.updateReference(r.id, { note });
</script>

<section class="refs" data-testid="style-references" aria-labelledby="refs-title">
  <div class="head">
    <h3 id="refs-title">Reference board</h3>
    <span class="count">{refs.filter((r) => r.verdict === "like").length} like this, {refs.filter((r) => r.verdict === "not").length} not this</span>
  </div>
  <div
    class="drop"
    class:over
    role="group"
    aria-label="Add a reference"
    ondragover={(e) => { e.preventDefault(); over = true; }}
    ondragleave={() => (over = false)}
    ondrop={drop}
    onpaste={paste}
  >
    <button type="button" class="pick" onclick={() => fileInput?.click()}>
      <ImagePlus size={16} strokeWidth={1.75} aria-hidden="true" />
      <span>Drop or paste a screenshot, or <u>choose one</u></span>
    </button>
    <input bind:this={fileInput} type="file" accept="image/*" multiple hidden onchange={(e) => readFiles((e.currentTarget as HTMLInputElement).files)} />
    <form class="url" onsubmit={(e) => { e.preventDefault(); addUrl(); }}>
      <Input bind:value={url} label="Web address" placeholder="Paste a web address" size="sm" invalid={bad} message={bad ? "That does not look like a web address." : undefined} oninput={() => (bad = false)} data-testid="style-ref-url">
        {#snippet icon()}<Globe size={13} aria-hidden="true" />{/snippet}
      </Input>
      <Button size="sm" type="submit" disabled={!url.trim()}>Add</Button>
    </form>
  </div>

  {#if refs.length === 0}
    <p class="empty">No references yet. Two or three are enough: one you love, one you never want.</p>
  {:else}
    <ul class="tiles">
      {#each refs as r (r.id)}
        <li class="tile" class:not={r.verdict === "not"} data-testid="style-ref" data-verdict={r.verdict}>
          <div class="thumb">
            {#if r.kind === "image"}<img src={r.src} alt={r.title} />
            {:else}<div class="site"><Globe size={20} strokeWidth={1.5} aria-hidden="true" /><span title={r.src}>{r.title}</span></div>{/if}
            <span class="badge" class:neg={r.verdict === "not"}>{r.verdict === "like" ? "Like this" : "Not this"}</span>
          </div>
          <div class="body">
            <div class="row">
              <span class="title" title={r.title}>{r.title}</span>
              <div class="seg" role="group" aria-label="Verdict for {r.title}">
                <button type="button" class:on={r.verdict === "like"} aria-pressed={r.verdict === "like"} aria-label="Like this" title="Like this" onclick={() => studio.updateReference(r.id, { verdict: "like" })}><ThumbsUp size={13} aria-hidden="true" /></button>
                <button type="button" class:on={r.verdict === "not"} class="neg" aria-pressed={r.verdict === "not"} aria-label="Not this" title="Not this" onclick={() => studio.updateReference(r.id, { verdict: "not" })}><ThumbsDown size={13} aria-hidden="true" /></button>
              </div>
              <IconButton label="Remove reference" size="sm" onclick={() => studio.removeReference(r.id)}><Trash2 size={13} /></IconButton>
            </div>
            <input class="note" value={r.note} placeholder="Add a note: what about it?" aria-label="Note for {r.title}" onchange={(e) => setNote(r, (e.currentTarget as HTMLInputElement).value)} />
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .refs { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  .head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s-3); }
  h3 { margin: 0; font-size: var(--fs-13); font-weight: var(--w-strong); }
  .count { font-size: var(--fs-12); color: var(--text-3); }
  .drop { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3); border: 1px dashed var(--border-strong); border-radius: var(--radius-md); background: var(--bg-1); transition: border-color var(--dur-instant) var(--ease-out), background var(--dur-instant) var(--ease-out); }
  .drop.over { border-color: var(--accent); background: var(--accent-wash); }
  .pick { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-2); border: 0; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; border-radius: var(--radius-sm); text-align: left; }
  .pick:hover { color: var(--text-1); background: var(--bg-3); }
  .pick:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .url { display: flex; gap: var(--s-2); align-items: flex-end; }
  .url :global(> :first-child) { flex: 1; min-width: 0; }
  .empty { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .tiles { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: var(--s-3); }
  .tile { display: flex; flex-direction: column; min-width: 0; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); overflow: hidden; }
  .tile.not { border-color: color-mix(in oklch, var(--danger) 45%, var(--border-subtle)); }
  .thumb { position: relative; aspect-ratio: 16 / 10; background: var(--bg-0); overflow: hidden; }
  .thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .tile.not .thumb img { filter: grayscale(0.5); opacity: 0.8; }
  .site { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--s-2); padding: var(--s-3); color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); text-align: center; }
  .site span { color: var(--text-2); word-break: break-all; }
  .badge { position: absolute; top: var(--s-2); left: var(--s-2); padding: 1px var(--s-2); border-radius: var(--radius-xs); font-size: var(--fs-11); font-weight: var(--w-strong); background: var(--bg-0); color: var(--success); border: 1px solid var(--border-subtle); }
  .badge.neg { color: var(--danger); }
  .body { display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-2) var(--s-2) var(--s-2) var(--s-3); }
  .row { display: flex; align-items: center; gap: var(--s-1); min-width: 0; }
  .title { flex: 1; min-width: 0; font-size: var(--fs-12); font-weight: var(--w-medium); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .seg { display: inline-flex; gap: 1px; padding: 1px; border-radius: var(--radius-sm); background: var(--bg-1); border: 1px solid var(--border-subtle); }
  .seg button { display: inline-flex; align-items: center; justify-content: center; width: 24px; height: 20px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; }
  .seg button:hover { color: var(--text-1); }
  .seg button.on { background: var(--bg-4); color: var(--success); }
  .seg button.on.neg { color: var(--danger); }
  .seg button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .note { width: 100%; min-width: 0; padding: 2px 0; border: 0; border-bottom: 1px solid transparent; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); }
  .note::placeholder { color: var(--text-3); }
  .note:hover { border-bottom-color: var(--border-subtle); }
  .note:focus { outline: none; border-bottom-color: var(--accent); color: var(--text-1); }
</style>
