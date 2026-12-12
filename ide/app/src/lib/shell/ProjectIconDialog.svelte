<!-- The "Change icon" dialog, mounted once by the shell. -->
<script lang="ts">
  import { Dialog, IconPicker, toast } from "../ui";
  import { projects } from "../state/projects.svelte";
  import type { ProjectIconSpec } from "../state/projects.svelte";
  import { iconEditor } from "./iconEditor.svelte";

  const project = $derived(projects.list.find((p) => p.id === iconEditor.projectId) ?? null);
  let open = $state(false);
  function pick(id: string, name: string, icon: ProjectIconSpec) {
    projects.setIcon(id, icon);
    iconEditor.projectId = null;
    toast({ kind: "success", title: `Icon updated for ${name}` });
  }
  $effect(() => {
    open = !!project;
  });
</script>

<Dialog bind:open title="Change icon" size="sm" onclose={() => (iconEditor.projectId = null)} data-testid="icon-dialog">
  {#if project}
    {#key project.id}
      <IconPicker {project} onpick={(icon) => pick(project.id, project.name, icon)} />
    {/key}
  {/if}
</Dialog>
