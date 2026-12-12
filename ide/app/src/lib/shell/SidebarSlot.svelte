<!-- Put this in a view to fill the shell sidebar while the view is active. Renders nothing in place. -->
<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { sidebar, type SidebarContent } from "./slots.svelte";
  let { view, title, children, actions }: { view: string; title: string; children: Snippet; actions?: Snippet } = $props();
  $effect(() => {
    // Track only the props; the store write itself is untracked so this effect never depends on what it writes.
    const c: SidebarContent = { title, content: children, actions };
    const v = view;
    untrack(() => sidebar.set(v, c));
    return () => untrack(() => sidebar.clear(v, c));
  });
</script>
