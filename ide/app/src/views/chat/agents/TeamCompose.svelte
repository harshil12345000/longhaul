<!-- "Say something to the team" for a chat. The message goes through the chat's normal send path with a prefix
     so the agent knows who it is for: "[Message to all subagents] ..." or, with @tags, "[Message to Planner,
     Builder] ...". Typing @ offers the chat's real subagents. Off, with a plain hint, while the chat has none. -->
<script lang="ts">
  import Send from "@lucide/svelte/icons/send";
  import { Button } from "../../../lib/ui";
  import { buildTeamMessage, insertMention, mentionAt, mentionMatches, type AgentInfo } from "./agents.logic";

  let { agents, busy = false, onsend }: { agents: AgentInfo[]; busy?: boolean; onsend: (text: string) => Promise<boolean> } = $props();

  let text = $state("");
  let caret = $state(0);
  let input = $state<HTMLInputElement | null>(null);
  let pick = $state(0);
  let closed = $state(false);
  let error = $state("");

  const none = $derived(agents.length === 0);
  const at = $derived(closed ? null : mentionAt(text, caret));
  const matches = $derived(at ? mentionMatches(at.query, agents) : []);
  const popup = $derived(!!at && matches.length > 0);
  const built = $derived(buildTeamMessage(text, agents));
  const to = $derived(built.ok && built.to.length ? built.to.join(", ") : "all subagents");

  function sync() {
    caret = input?.selectionStart ?? text.length;
    closed = false;
    error = "";
  }
  function choose(a: AgentInfo) {
    if (!at) return;
    const r = insertMention(text, at, a.handle);
    text = r.text;
    pick = 0;
    requestAnimationFrame(() => {
      input?.focus();
      input?.setSelectionRange(r.caret, r.caret);
      caret = r.caret;
    });
  }
  function keys(e: KeyboardEvent) {
    if (!popup) return;
    if (e.key === "ArrowDown") { e.preventDefault(); pick = (pick + 1) % matches.length; }
    else if (e.key === "ArrowUp") { e.preventDefault(); pick = (pick - 1 + matches.length) % matches.length; }
    else if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); choose(matches[Math.min(pick, matches.length - 1)]); }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closed = true; }
  }
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (popup) return;
    if (!built.ok) { error = built.reason; return; }
    if (await onsend(built.text)) { text = ""; caret = 0; }
  }
</script>

<form class="compose" onsubmit={submit} data-testid="team-compose" aria-label="Message the subagents">
  {#if popup}
    <ul class="pop" id="team-mentions" role="listbox" aria-label="Subagents to tag" data-testid="team-mentions">
      {#each matches as a, i (a.id)}
        <li role="option" id="team-mention-{i}" aria-selected={i === pick} class:on={i === pick} data-testid="team-mention">
          <button type="button" tabindex="-1" onmousedown={(e) => { e.preventDefault(); choose(a); }} onmouseenter={() => (pick = i)}>
            <span class="dot {a.state}" aria-hidden="true"></span><span class="nm">{a.name}</span><span class="h">@{a.handle}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="row">
    <input
      bind:this={input}
      bind:value={text}
      class="field"
      type="text"
      placeholder={none ? "No subagents to message yet" : "Say something to the team, @ to tag one"}
      aria-label="Say something to the team"
      role="combobox"
      aria-expanded={popup}
      aria-controls="team-mentions"
      aria-autocomplete="list"
      aria-activedescendant={popup ? `team-mention-${pick}` : undefined}
      aria-describedby="team-compose-hint"
      disabled={none}
      data-testid="team-say"
      oninput={sync}
      onclick={sync}
      onkeyup={(e) => { if (e.key.startsWith("Arrow") && !popup) sync(); }}
      onkeydown={keys}
      onblur={() => (closed = true)}
      onfocus={sync}
    />
    <Button type="submit" disabled={none || busy || !text.trim()}>{#snippet icon()}<Send size={14} />{/snippet}Send</Button>
  </div>
  <p class="hint" id="team-compose-hint" class:err={!!error} data-testid="team-compose-hint">
    {#if none}This chat has not started a subagent. Once it does, a message here reaches them through the chat.
    {:else if error}{error}
    {:else}Goes to <b>{to}</b> through this chat.{#if !(built.ok && built.to.length)}{" "}Type @ to pick who.{/if}{/if}
  </p>
</form>

<style>
  .compose { position: relative; display: flex; flex-direction: column; gap: var(--s-1); padding: var(--s-2) var(--s-4) var(--s-3); flex: none; }
  .row { display: flex; gap: var(--s-2); }
  .field {
    flex: 1; min-width: 0; height: var(--control-height); padding: 0 var(--s-3); box-sizing: border-box;
    background: var(--bg-1); color: var(--text-1); border: 1px solid var(--border-control, var(--border-strong)); border-radius: var(--radius-sm); font: inherit; font-size: var(--fs-13); outline: 0;
  }
  .field::placeholder { color: var(--text-3); }
  .field:focus-visible { border-color: var(--accent); box-shadow: var(--focus-ring); }
  .field:disabled { opacity: 0.6; cursor: not-allowed; }
  .hint { margin: 0; font-size: var(--fs-11); color: var(--text-3); line-height: 1.4; }
  .hint b { color: var(--text-2); font-weight: var(--w-medium); }
  .hint.err { color: var(--danger); }
  .pop {
    position: absolute; left: var(--s-4); right: var(--s-4); bottom: calc(100% - var(--s-2)); z-index: 5; margin: 0; padding: var(--s-1); list-style: none;
    background: var(--bg-4); border: 1px solid var(--border-strong); border-radius: var(--radius-md); box-shadow: var(--shadow-overlay, 0 8px 24px rgb(0 0 0 / 0.3)); max-height: 220px; overflow: auto;
  }
  .pop button { display: flex; align-items: center; gap: var(--s-2); width: 100%; height: 28px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-1); font: inherit; font-size: var(--fs-12); text-align: left; cursor: pointer; }
  .pop li.on button { background: var(--bg-3); }
  .nm { font-weight: var(--w-medium); }
  .h { margin-left: auto; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--text-3); flex: none; }
  .dot.working { background: var(--info); }
  .dot.done { background: var(--success); }
  .dot.waiting { background: var(--warn); }
  .dot.failed { background: var(--danger); }
</style>
