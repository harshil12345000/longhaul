<!-- New skill: name, where it lives, a description agents read to decide when to load it, and the body.
     Shows the exact folder it will create. -->
<script lang="ts">
  import { Button, Dialog, Input, Textarea, toast } from "../../lib/ui";
  import { app } from "../../lib/state/app.svelte";
  import { files } from "../files/files.svelte";
  import { skillDir, skillNameError, skillTemplate, slugify } from "./library.logic";
  import { library } from "./store.svelte";

  let { open = $bindable(false) }: { open?: boolean } = $props();

  let name = $state("");
  let touched = $state(false);
  let scope = $state<"project" | "user">("project");
  let description = $state("");
  let body = $state(skillTemplate(""));
  let saving = $state(false);

  const taken = $derived((library.lib?.skills ?? []).filter((s) => s.scope === scope).map((s) => s.id));
  const error = $derived(skillNameError(name, taken));
  const dir = $derived(library.lib ? skillDir(scope, name || "my-skill", library.lib.root, library.lib.home) : "");
  const shortDir = $derived(scope === "project" ? `.claude/skills/${name || "my-skill"}/` : `~/.claude/skills/${name || "my-skill"}/`);
  const valid = $derived(!error && description.trim().length > 0 && body.trim().length > 0);

  $effect(() => {
    if (open) {
      name = "";
      touched = false;
      scope = "project";
      description = "";
      body = skillTemplate("");
    }
  });

  async function create() {
    touched = true;
    if (!valid) return;
    saving = true;
    const it = await library.newSkill(scope, name, description.trim(), body);
    saving = false;
    if (!it) return;
    open = false;
    toast({
      kind: "success",
      title: `Created ${name}`,
      description: `${shortDir}SKILL.md. Agents can use it from their next turn.`,
      action: { label: "Open", run: () => { app.open("files"); void files.openFile(it.path); } },
    });
  }
</script>

<Dialog bind:open title="New skill" description="A skill is a folder with a SKILL.md file: instructions an agent loads when the description matches the task." size="lg" data-testid="library-new-skill-dialog">
  <div class="form">
    <div class="two">
      <Input
        label="Name"
        mono
        bind:value={name}
        placeholder="review-checkout-copy"
        invalid={touched && !!error}
        message={touched && error ? error : "Lowercase words joined by hyphens."}
        oninput={() => (touched = true)}
        data-testid="new-skill-name"
      />
      <div class="where" role="radiogroup" aria-label="Where it lives">
        <span class="lbl">Where it lives</span>
        <div class="opts">
          <button role="radio" aria-checked={scope === "project"} class:on={scope === "project"} onclick={() => (scope = "project")}>This project</button>
          <button role="radio" aria-checked={scope === "user"} class:on={scope === "user"} onclick={() => (scope = "user")}>All my projects</button>
        </div>
      </div>
    </div>
    <Input
      label="When to use it"
      bind:value={description}
      placeholder="Use when writing or reviewing text on checkout pages."
      message="Agents read this line to decide whether to load the skill."
      oninput={() => { if (!touched && !name) name = slugify(description.split(/[.:]/)[0]).split("-").slice(0, 4).join("-"); }}
      data-testid="new-skill-description"
    />
    <Textarea label="Instructions" mono bind:value={body} autosize maxRows={12} data-testid="new-skill-body" />
    <p class="path">Creates <span class="mono" title={dir}>{shortDir}SKILL.md</span></p>
  </div>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" loading={saving} disabled={!valid} onclick={create} data-testid="new-skill-create">Create skill</Button>
  {/snippet}
</Dialog>

<style>
  .form { display: flex; flex-direction: column; gap: var(--s-4); }
  .two { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s-4); align-items: start; }
  .where { display: flex; flex-direction: column; gap: var(--s-1); }
  .lbl { font-size: var(--fs-12); color: var(--text-2); }
  .opts { display: inline-flex; padding: 2px; gap: 2px; border-radius: var(--radius-sm); background: var(--bg-2); border: 1px solid var(--border-control); }
  .opts button { height: calc(var(--control-height) - 2px); padding: 0 var(--s-3); border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .opts button.on { background: var(--bg-4); color: var(--text-1); }
  .opts button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .path { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .mono { font-family: var(--font-mono); color: var(--text-2); }
</style>
