<!-- The full Files page (reached from the command palette): explorer and source control in the shell sidebar.
     The developer pane lab (lab.svelte.ts) borrows this page. -->
<script lang="ts">
  import FilesPane from "./FilesPane.svelte";
  import PaneLab from "./PaneLab.svelte";
  import { lab } from "./lab.svelte";
</script>

{#if lab.open}<PaneLab />{:else}<FilesPane placement="page" />{/if}
