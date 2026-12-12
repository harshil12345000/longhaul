<!-- Claude asks before it acts. Shows exactly what would run (command or paths) and three answers.
     Once answered it folds to one quiet line. -->
<script lang="ts">
  import ShieldQuestion from "@lucide/svelte/icons/shield-question-mark";
  import { Button } from "../../lib/ui";
  import { relPath, type Decision, type PermissionItem } from "./chat.logic";

  let { item, cwd, onanswer }: { item: PermissionItem; cwd: string; onanswer: (d: Decision) => void } = $props();

  const input = $derived((item.input && typeof item.input === "object" ? item.input : {}) as Record<string, unknown>);
  const s = (k: string) => (typeof input[k] === "string" ? (input[k] as string) : "");
  const command = $derived(s("command"));
  const paths = $derived(
    [s("file_path"), s("notebook_path"), s("path")].filter(Boolean).map((p) => relPath(p, cwd)),
  );
  const what = $derived(
    item.toolName === "Bash" || item.toolName === "PowerShell" ? "run a command"
    : item.toolName === "Edit" || item.toolName === "MultiEdit" ? "edit a file"
    : item.toolName === "Write" ? "write a file"
    : item.toolName === "WebFetch" ? "open a web page"
    : `use ${item.toolName}`,
  );
  const extra = $derived(command || paths.length ? "" : JSON.stringify(item.input, null, 2));
  const WORDS = { allowed: "Allowed once", always: "Always allowed", denied: "Denied", expired: "Not answered", pending: "" };
</script>

{#if item.state === "pending"}
  <div class="perm" role="group" aria-label="Claude asks to {what}" data-testid="permission-card">
    <div class="title">
      <ShieldQuestion size={16} strokeWidth={1.75} aria-hidden="true" />
      <span>Claude wants to {what}</span>
    </div>
    {#if s("description")}<p class="why">{s("description")}</p>{/if}
    {#if command}<!-- svelte-ignore a11y_no_noninteractive_tabindex --><pre class="cmd sh" tabindex="0">{command}</pre>{/if}
    {#each paths as p (p)}<div class="path" title={p}>{p}</div>{/each}
    {#if extra}<!-- svelte-ignore a11y_no_noninteractive_tabindex --><pre class="cmd" tabindex="0">{extra}</pre>{/if}
    <div class="actions">
      <Button variant="primary" size="sm" data-testid="permission-allow" onclick={() => onanswer("allowed")}>Allow</Button>
      <Button size="sm" data-testid="permission-always" onclick={() => onanswer("always")}>Always allow</Button>
      <Button variant="ghost" size="sm" data-testid="permission-deny" onclick={() => onanswer("denied")}>Deny</Button>
      <span class="hint">Runs on this computer in {cwd.split(/[\\/]/).pop() || "the project folder"}</span>
    </div>
  </div>
{:else}
  <div class="done {item.state}" data-testid="permission-answered">
    <span class="dot" aria-hidden="true"></span>
    <span>{WORDS[item.state]}:</span>
    <span class="mono" title={command || paths[0] || item.toolName}>{command || paths[0] || item.toolName}</span>
  </div>
{/if}

<style>
  .perm {
    margin: var(--s-3) 0; padding: var(--s-4); border-radius: var(--radius-md);
    border: 1px solid color-mix(in oklch, var(--warn) 55%, var(--border-subtle));
    background: color-mix(in oklch, var(--warn) 6%, var(--bg-2));
    display: flex; flex-direction: column; gap: var(--s-3);
  }
  .title { display: flex; align-items: center; gap: var(--s-2); font-weight: var(--w-strong); color: var(--text-1); }
  .title :global(svg) { color: var(--warn); }
  .why { margin: 0; color: var(--text-2); }
  .cmd {
    margin: 0; padding: var(--s-3); background: var(--bg-0); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm);
    font-family: var(--font-mono); font-size: var(--fs-12); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text-1); user-select: text;
    max-height: 200px; overflow: auto;
  }
  .cmd:focus-visible { outline: 0; box-shadow: inset 0 0 0 2px var(--accent); }
  .sh { display: block; }
  .sh::before { content: "$ "; color: var(--accent); }
  .path { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .hint { margin-left: auto; color: var(--text-3); font-size: var(--fs-12); display: inline-flex; gap: var(--s-1); align-items: center; }
  .done { display: flex; align-items: center; gap: var(--s-2); margin: var(--s-1) 0 var(--s-2); color: var(--text-3); font-size: var(--fs-12); min-width: 0; }
  .done .mono { font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--text-3); flex: none; }
  .allowed .dot, .always .dot { background: var(--success); }
  .denied .dot { background: var(--danger); }
</style>
