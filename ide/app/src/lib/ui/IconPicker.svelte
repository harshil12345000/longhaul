<!-- Chooses a project icon: Auto (initials), Emoji, Glyph and color, or an uploaded image (resized to 128 px).
     Calls `onpick` with the new spec; the caller saves it. -->
<script lang="ts">
  import type { ProjectIconSpec } from "../state/projects.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";
  import Tabs from "./Tabs.svelte";
  import Button from "./Button.svelte";
  import Input from "./Input.svelte";
  import { PROJECT_GLYPHS, iconFor } from "./icons";
  import { imageToDataUrl } from "./iconImage";
  import { hueFor } from "./projectIcon.logic";
  import Upload from "@lucide/svelte/icons/upload";

  interface Props {
    project: { id: string; name: string; icon?: ProjectIconSpec };
    onpick: (icon: ProjectIconSpec) => void;
  }
  let { project, onpick }: Props = $props();

  const EMOJI = ["🚀", "🛒", "📦", "🧪", "🌱", "🔥", "💎", "⚡", "🎨", "📚", "🧠", "🛠️", "🎯", "🌙", "☀️", "🍋", "🐙", "🦊", "🐝", "🎧", "📈", "🗺️", "🏠", "✈️"];
  const HUES = [0, 30, 60, 90, 150, 200, 240, 280, 320];
  // svelte-ignore state_referenced_locally (the picker opens fresh each time)
  let tab = $state<string>(project.icon?.kind && project.icon.kind !== "auto" ? project.icon.kind : "auto");
  // svelte-ignore state_referenced_locally
  let hue = $state(project.icon?.kind === "glyph" ? project.icon.hue : hueFor(project.id || project.name));
  let custom = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);
  let file: HTMLInputElement | undefined = $state();

  async function upload(e: Event) {
    const f = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!f) return;
    busy = true;
    error = null;
    try {
      onpick({ kind: "image", dataUrl: await imageToDataUrl(f) });
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
      if (file) file.value = "";
    }
  }
</script>

<div class="picker" data-testid="icon-picker">
  <div class="preview">
    <ProjectIcon {project} size={40} />
    <span class="pname">{project.name}</span>
  </div>
  <Tabs label="Icon type" variant="pills" bind:value={tab} items={[
    { id: "auto", label: "Initials" },
    { id: "emoji", label: "Emoji" },
    { id: "glyph", label: "Symbol" },
    { id: "image", label: "Image" },
  ]} />

  {#if tab === "auto"}
    <p class="note">Initials on a color picked from the name. It stays the same every time.</p>
    <Button size="sm" onclick={() => onpick({ kind: "auto" })} data-testid="icon-auto">Use initials</Button>
  {:else if tab === "emoji"}
    <div class="grid emoji" role="listbox" aria-label="Emoji">
      {#each EMOJI as e (e)}
        <button type="button" role="option" aria-selected={project.icon?.kind === "emoji" && project.icon.emoji === e} aria-label="Use {e}" onclick={() => onpick({ kind: "emoji", emoji: e })}>{e}</button>
      {/each}
    </div>
    <form class="row" onsubmit={(e) => { e.preventDefault(); const v = custom.trim(); if (v) onpick({ kind: "emoji", emoji: [...v].slice(0, 2).join("") }); }}>
      <Input size="sm" bind:value={custom} placeholder="Or type any emoji" aria-label="Custom emoji" />
      <Button size="sm" type="submit">Use</Button>
    </form>
  {:else if tab === "glyph"}
    <div class="hues" role="radiogroup" aria-label="Color">
      {#each HUES as h (h)}
        <button type="button" role="radio" aria-checked={hue === h} aria-label="Color {h}" class="hue" class:on={hue === h} style:--pi-hue={h} onclick={() => (hue = h)}></button>
      {/each}
    </div>
    <div class="grid" role="listbox" aria-label="Symbol">
      {#each PROJECT_GLYPHS as g (g)}
        {@const G = iconFor(g)}
        <button type="button" role="option" aria-selected={project.icon?.kind === "glyph" && project.icon.glyph === g} aria-label="Use {g}" class="gl" style:--pi-hue={hue} onclick={() => onpick({ kind: "glyph", glyph: g, hue })}><G size={16} strokeWidth={2} /></button>
      {/each}
    </div>
  {:else}
    <p class="note">PNG, JPG, SVG or WebP. It is cropped to a square and stored at 128 px with the project.</p>
    <input bind:this={file} type="file" accept="image/png,image/jpeg,image/svg+xml,image/webp,image/gif" hidden onchange={upload} data-testid="icon-file" />
    <Button size="sm" loading={busy} onclick={() => file?.click()}>
      {#snippet icon()}<Upload size={14} />{/snippet}
      Choose an image
    </Button>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
  {/if}
</div>

<style>
  .picker { display: flex; flex-direction: column; gap: var(--s-4); width: 300px; max-width: 100%; }
  .preview { display: flex; align-items: center; gap: var(--s-3); }
  .pname { font-weight: var(--w-strong); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .note { margin: 0; font-size: var(--fs-12); color: var(--text-2); line-height: var(--lh-prose); }
  .err { margin: 0; font-size: var(--fs-12); color: var(--danger); }
  .grid { display: grid; grid-template-columns: repeat(6, 1fr); gap: var(--s-1); }
  .grid button {
    height: 36px; display: flex; align-items: center; justify-content: center; padding: 0; border: 1px solid transparent;
    border-radius: var(--radius-sm); background: var(--bg-3); cursor: pointer; font-size: 18px; color: var(--text-1);
  }
  .grid button:hover { border-color: var(--border-control); }
  .grid button[aria-selected="true"] { border-color: var(--accent); }
  .grid .gl { background: oklch(0.42 0.09 var(--pi-hue)); color: oklch(0.97 0.01 var(--pi-hue)); }
  .hues { display: flex; gap: var(--s-2); flex-wrap: wrap; }
  .hue { width: 22px; height: 22px; padding: 0; border-radius: 50%; border: 2px solid transparent; background: oklch(0.42 0.09 var(--pi-hue)); cursor: pointer; }
  .hue.on { border-color: var(--text-1); }
  .row { display: flex; gap: var(--s-2); align-items: flex-end; }
  .row :global(.field) { flex: 1; }
</style>
