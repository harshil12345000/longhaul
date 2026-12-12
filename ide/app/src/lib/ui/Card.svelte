<!-- Card: bg-2, radius-md, top highlight. Content sets the size; no uniform grids.
     `interactive` makes the whole card a button target (hover lifts the border). -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  export interface CardProps extends HTMLAttributes<HTMLDivElement> {
    selected?: boolean;
    interactive?: boolean;
    padding?: "none" | "sm" | "md" | "lg";
    children: Snippet;
  }
</script>

<script lang="ts">
  let { selected = false, interactive = false, padding = "md", children, class: cls = "", ...rest }: CardProps = $props();
</script>

<div class="card pad-{padding} {cls}" class:selected class:interactive {...rest}>
  {@render children()}
</div>

<style>
  .card {
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    box-shadow: var(--highlight-top);
    min-width: 0;
  }
  .pad-sm { padding: var(--s-3); }
  .pad-md { padding: var(--s-5); }
  .pad-lg { padding: var(--s-7); }
  .interactive { cursor: pointer; transition: border-color var(--dur-instant) var(--ease-out); }
  .interactive:hover { border-color: var(--border-control); }
  .selected { border-color: var(--accent); }
</style>
