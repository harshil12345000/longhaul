<!-- A one line text setting. It saves when you press Enter or leave the field, and only when the text is fine:
     a problem is explained under the field and nothing is saved. Escape puts the stored text back. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../../lib/state/app.svelte";
  import { Input } from "../../lib/ui";
  import { entry } from "./catalog";
  import { getPath } from "./defaults";
  import { sv } from "./screen.svelte";

  interface Props {
    path: string;
    mono?: boolean;
    placeholder?: string;
    /** Returns a plain words problem, or null when the text is fine. Empty text is allowed unless `required`. */
    validate?: (text: string) => string | null;
    required?: boolean;
    trailing?: Snippet;
    testid?: string;
    label?: string;
    spellcheck?: boolean;
  }
  let { path, mono = false, placeholder, validate, required = false, trailing, testid, label, spellcheck = false }: Props = $props();

  const stored = $derived(String(getPath(app.settings, path) ?? ""));
  /** What the person is typing, or null when they are not editing. */
  let draft = $state<string | null>(null);
  let refused = $state<string | null>(null);
  const shown = $derived(draft ?? stored);
  const problem = $derived.by(() => {
    if (draft === null) return null;
    const t = draft.trim();
    if (t === "" && !required) return null;
    if (t === "" && required) return "This cannot be empty.";
    return validate ? validate(t) : null;
  });

  async function commit() {
    if (draft === null) return;
    const text = draft.trim();
    if (problem) return;
    if (text === stored) {
      draft = null;
      return;
    }
    const ok = await sv.set(path, text);
    if (ok) {
      draft = null;
      refused = null;
    } else {
      refused = "Longhaul could not save that.";
    }
  }
  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commit();
    } else if (e.key === "Escape" && draft !== null) {
      e.preventDefault();
      e.stopPropagation();
      draft = null;
      refused = null;
    }
  }
</script>

<Input
  bind:value={() => shown, (v) => { draft = v; refused = null; }}
  label={undefined}
  aria-label={label ?? entry(path).label}
  {mono}
  {placeholder}
  {trailing}
  {spellcheck}
  invalid={Boolean(problem || refused)}
  message={problem ?? refused ?? undefined}
  data-testid={testid}
  onblur={() => void commit()}
  onkeydown={keydown}
/>
