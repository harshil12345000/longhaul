<!-- An image a turn named, shown inline: a thumbnail card (at most 480 px wide) that opens a lightbox with the
     path, Copy path and Open in Files. Project images load through `chat_image` (a path guarded, size limited read
     of the project folder, returned as a data URL) only when the card scrolls into view; a path that does not
     exist shows nothing. Remote images never load by themselves: the card asks first. -->
<script module lang="ts">
  import { call } from "../../lib/ipc/index";
  interface Loaded { path: string; media_type: string; bytes: number; data_url: string }
  // Rows remount as the list scrolls: one read per image per app run (a small cache, oldest dropped first).
  const cache = new Map<string, Promise<Loaded>>();
  function load(root: string, path: string): Promise<Loaded> {
    const k = `${root}|${path}`.toLowerCase();
    let p = cache.get(k);
    if (!p) {
      p = call<Loaded>("chat_image", { root, path });
      p.catch(() => cache.delete(k));
      cache.set(k, p);
      if (cache.size > 40) cache.delete(cache.keys().next().value as string);
    }
    return p;
  }
</script>

<script lang="ts">
  import Copy from "@lucide/svelte/icons/copy";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Globe from "@lucide/svelte/icons/globe";
  import { app } from "../../lib/state/app.svelte";
  import { Button, Dialog, toast } from "../../lib/ui";
  import { relPath } from "./chat.logic";
  import { baseName, resolvePath, type ImageRef } from "./output.logic";

  let { ref, cwd }: { ref: ImageRef; cwd: string } = $props();

  let status = $state<"idle" | "ok" | "gone">("idle");
  let src = $state("");
  let size = $state("");
  let full = $state("");
  let open = $state(false);
  let asked = $state(false);
  let natural = $state<{ w: number; h: number } | null>(null);
  const name = $derived(ref.kind === "local" ? baseName(ref.path) : baseName(ref.url.split("?")[0]) || "image");
  const alt = $derived(ref.alt || name);
  const shownPath = $derived(ref.kind === "local" ? relPath(full || resolvePath(ref.path, cwd), cwd) : ref.url);

  function fmtBytes(n: number): string {
    return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
  }

  /** Loads when the card comes near the viewport. */
  function lazy(node: HTMLElement) {
    if (ref.kind !== "local") return;
    const go = () => {
      if (status !== "idle" || ref.kind !== "local") return;
      load(cwd, resolvePath(ref.path, cwd)).then(
        (r) => { src = r.data_url; full = r.path; size = fmtBytes(r.bytes); status = "ok"; },
        () => (status = "gone"),
      );
    };
    if (typeof IntersectionObserver === "undefined") return go();
    const io = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) { io.disconnect(); go(); } }, { rootMargin: "200px" });
    io.observe(node);
    return { destroy: () => io.disconnect() };
  }

  async function copyPath() {
    try {
      await navigator.clipboard.writeText(full || (ref.kind === "local" ? resolvePath(ref.path, cwd) : ref.url));
      toast({ kind: "success", title: "Path copied" });
    } catch {
      toast({ kind: "danger", title: "Could not copy the path", description: "The clipboard is not available here." });
    }
  }
  async function openInFiles() {
    if (ref.kind !== "local") return;
    open = false;
    const { files } = await import("../files/files.svelte");
    void files.openFile(relPath(full || resolvePath(ref.path, cwd), cwd));
    app.open("files");
  }
</script>

{#if ref.kind === "remote" && !asked}
  <div class="remote" data-testid="chat-image-remote">
    <Globe size={13} aria-hidden="true" />
    <span class="rt" title={ref.url}>{alt} <span class="host">from {(() => { try { return new URL(ref.url).host; } catch { return "the web"; } })()}</span></span>
    <button type="button" class="show" onclick={() => { asked = true; src = ref.url; status = "ok"; }}>Show</button>
  </div>
{:else if status === "ok"}
  <figure class="card" data-testid="chat-image">
    <button type="button" class="thumb" aria-label="Open {alt} larger" title={shownPath} onclick={() => (open = true)}>
      <img {src} {alt} loading="lazy" decoding="async" referrerpolicy="no-referrer"
        onload={(e) => { const i = e.currentTarget as HTMLImageElement; natural = { w: i.naturalWidth, h: i.naturalHeight }; }}
        onerror={() => (status = "gone")} />
    </button>
    <figcaption>
      <span class="nm" title={shownPath}>{name}</span>
      {#if natural}<span class="meta">{natural.w} × {natural.h}</span>{/if}
      {#if size}<span class="meta">{size}</span>{/if}
    </figcaption>
  </figure>
{:else if status === "idle" && ref.kind === "local"}
  <span class="sentinel" use:lazy aria-hidden="true"></span>
{/if}

<Dialog bind:open title={name} size="lg" data-testid="image-lightbox">
  <div class="big"><img {src} {alt} referrerpolicy="no-referrer" /></div>
  <p class="path" title={shownPath}>{shownPath}</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={copyPath} data-testid="image-copy-path">{#snippet icon()}<Copy size={13} />{/snippet}Copy path</Button>
    {#if ref.kind === "local"}<Button onclick={openInFiles} data-testid="image-open-files">{#snippet icon()}<FolderOpen size={13} />{/snippet}Open in Files</Button>{/if}
  {/snippet}
</Dialog>

<style>
  .sentinel { display: block; height: 1px; }
  .card { display: inline-flex; flex-direction: column; gap: var(--s-1); margin: 0; max-width: min(480px, 100%); vertical-align: top; }
  .thumb {
    display: block; padding: 0; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); overflow: hidden; cursor: zoom-in;
    background: var(--bg-2); line-height: 0;
  }
  .thumb:hover { border-color: var(--border-strong); }
  .thumb:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .thumb img { display: block; max-width: 100%; max-height: 320px; width: auto; height: auto; object-fit: contain; }
  figcaption { display: flex; gap: var(--s-3); align-items: baseline; min-width: 0; padding: 0 2px; font-size: var(--fs-11); color: var(--text-3); }
  .nm { font-family: var(--font-mono); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .meta { font-family: var(--font-mono); white-space: nowrap; }
  .remote {
    display: inline-flex; align-items: center; gap: var(--s-2); max-width: min(480px, 100%); height: 30px; padding: 0 var(--s-1) 0 var(--s-3);
    border: 1px dashed var(--border-strong); border-radius: var(--radius-md); color: var(--text-2); font-size: var(--fs-12);
  }
  .rt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .host { color: var(--text-3); }
  .show { height: 22px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm); background: var(--bg-3); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .show:hover { background: var(--bg-4); }
  .show:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .big { display: grid; place-items: center; background: var(--bg-1); border-radius: var(--radius-md); padding: var(--s-2); }
  .big img { max-width: 100%; max-height: 62vh; object-fit: contain; }
  .path { margin: var(--s-3) 0 0; font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-2); overflow-wrap: anywhere; user-select: text; }
</style>
