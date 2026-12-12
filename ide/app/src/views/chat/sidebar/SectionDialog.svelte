<!-- New section or rename a section: one name, 1 to 30 characters, not used by another section of the
     project. Enter saves, Esc cancels. -->
<script lang="ts">
  import { Button, Dialog, Input } from "../../../lib/ui";
  import { MAX_SECTION_NAME, type Section, sectionNameError } from "../../../lib/state/chatView.logic";

  let {
    open = $bindable(false),
    projectName,
    sections,
    editing = null,
    chatName = null,
    onsave,
  }: {
    open?: boolean;
    projectName: string;
    sections: readonly Section[];
    /** The section being renamed; null for a new one. */
    editing?: Section | null;
    /** A new section made from a chat's menu: that chat moves into it. */
    chatName?: string | null;
    onsave: (name: string) => void;
  } = $props();

  let name = $state("");
  let touched = $state(false);
  let ref = $state<HTMLInputElement | null>(null);
  $effect(() => {
    if (!open) return;
    name = editing?.name ?? "";
    touched = false;
    requestAnimationFrame(() => ref?.select());
  });
  const error = $derived(sectionNameError(name, sections, editing?.id));
  const shownError = $derived(touched && name.trim() ? error : null);
  const description = $derived(
    editing ? `Rename this section in ${projectName}.` : chatName ? `“${chatName}” moves into the new section.` : `Sections group chats of ${projectName} your own way. Drag a chat onto a section, or use Move to section in its menu.`,
  );

  function save() {
    touched = true;
    if (error) return;
    onsave(name);
    open = false;
  }
</script>

<Dialog bind:open title={editing ? "Rename section" : "New section"} {description} size="sm" data-testid="section-dialog">
  <form onsubmit={(e) => { e.preventDefault(); save(); }}>
    <Input
      bind:value={name}
      bind:ref
      label="Name"
      placeholder="For example Streaks"
      maxlength={MAX_SECTION_NAME + 10}
      invalid={!!shownError}
      message={shownError ?? `${name.trim().length} of ${MAX_SECTION_NAME} characters`}
      data-testid="section-name-input"
      oninput={() => (touched = true)}
    />
  </form>
  {#snippet footer()}
    <Button variant="ghost" size="sm" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" size="sm" disabled={!!error} data-testid="section-save" onclick={save}>{editing ? "Rename" : "Create section"}</Button>
  {/snippet}
</Dialog>
