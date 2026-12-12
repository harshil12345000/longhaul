<!-- A project's icon: auto initials on a stable color, an emoji, an uploaded image, or a
     Lucide glyph on a chosen color. Rounded square like GitHub's. Decorative unless `label` is given. -->
<script lang="ts">
  import type { ProjectIconSpec } from "../state/projects.svelte";
  import { hueFor, initials } from "./projectIcon.logic";
  import { iconFor } from "./icons";

  interface Props {
    project: { id: string; name: string; icon?: ProjectIconSpec };
    size?: number;
    label?: string;
  }
  let { project, size = 20, label }: Props = $props();
  const spec = $derived<ProjectIconSpec>(project.icon ?? { kind: "auto" });
  const hue = $derived(spec.kind === "glyph" ? spec.hue : hueFor(project.id || project.name));
  const Glyph = $derived(spec.kind === "glyph" ? iconFor(spec.glyph) : null);
</script>

<span
  class="pi {spec.kind}"
  style:--size="{size}px"
  style:--pi-hue={hue}
  role={label ? "img" : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : "true"}
  data-testid="project-icon"
>
  {#if spec.kind === "emoji"}
    <span class="emoji">{spec.emoji}</span>
  {:else if spec.kind === "image"}
    <img src={spec.dataUrl} alt="" />
  {:else if Glyph}
    <Glyph size={Math.round(size * 0.6)} strokeWidth={2} />
  {:else}
    <span class="ini">{initials(project.name)}</span>
  {/if}
</span>

<style>
  .pi {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--size);
    height: var(--size);
    border-radius: calc(var(--size) * 0.28);
    overflow: hidden;
    /* Fixed L and C, so initials stay at AA contrast for every hue in both themes. */
    background: oklch(0.42 0.09 var(--pi-hue));
    color: oklch(0.97 0.01 var(--pi-hue));
    user-select: none;
  }
  .pi.emoji, .pi.image { background: var(--bg-3); }
  .ini { font-size: calc(var(--size) * 0.42); font-weight: var(--w-strong); letter-spacing: 0.02em; line-height: 1; font-variation-settings: "wdth" 88; }
  .emoji { font-size: calc(var(--size) * 0.66); line-height: 1; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
</style>
