<!-- The model and effort picker, simple on purpose: one pill ("Opus · High"), one small popover. Rows: "Let
     Longhaul choose", then one line per model (name and one word). Under them one ratchet with the model's real
     effort levels, the CLI's own (Low, Medium, High, Extra high, Max; models.ts says which model offers which),
     with one live sentence and, when a level is not offered, a plain reason. The brass tooth clicks into each
     notch and the pill text turns over to the new choice. Choices apply at once; Enter or Esc closes. Arrows move rows and notches.
     With two or more provider accounts (and only then) one slim account row sits on top ("Claude · work", opens a
     short list) and the pill starts with the account's name. -->
<script module lang="ts">
  export interface ModelChoice { provider: "claude" | "codex"; model: string; effort: string; auto: boolean }
  export interface ModelPickerProps {
    value: ModelChoice;
    onapply: (v: ModelChoice) => void;
    /** Providers enabled here. With two or more, a slim logo row switches between them. */
    allowed?: Array<"claude" | "codex">;
    open?: boolean;
    side?: "top" | "bottom";
    disabled?: boolean;
    "data-testid"?: string;
    /** Test id on the effort word inside the pill. */
    effortTestid?: string;
    /** Provider accounts this chat may run on. With two or more, one slim account row tops the popover and the
     *  pill shows the account's name. */
    accounts?: PickerAccount[];
    /** The id of the account the chat runs on. */
    account?: string | null;
    /** Picks another account. When the chat already started, the caller decides (for example Continue on). */
    onaccount?: (id: string) => void;
    /** Why the account cannot change here (shown under the account list), or null. */
    accountNote?: string | null;
  }
  export interface PickerAccount { id: string; kind: string; label: string; signed_in: boolean | null; email?: string | null }
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import { Popover } from "bits-ui";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import { overlay } from "./overlay.svelte";
  import { MODELS, clampEffort, effortLevel, effortSupport, modelById } from "./models";

  let {
    value, onapply, allowed = ["claude"], open = $bindable(false), side = "top", disabled = false,
    "data-testid": testid, effortTestid, accounts = [], account = null, onaccount, accountNote = null,
  }: ModelPickerProps = $props();

  const withAccounts = $derived(accounts.length >= 2);
  const acct = $derived(accounts.find((a) => a.id === account) ?? accounts[0] ?? null);
  const acctName = (a: PickerAccount) => `${a.kind === "codex" ? "Codex" : "Claude"} · ${a.label}`;
  /** Tooltip: the name, plus the signed in email when the CLI reported one. */
  const acctTitle = (a: PickerAccount) => (a.email?.trim() ? `${acctName(a)} · ${a.email.trim()}` : acctName(a));
  let acctOpen = $state(false);
  $effect(() => {
    if (!open) acctOpen = false;
  });
  function pickAccount(id: string) {
    acctOpen = false;
    // Always told, also for the account already shown: a shown default (the last used one) is not yet the chat's
    // own choice, and would follow whatever another chat starts on next.
    onaccount?.(id);
  }

  // Real provider marks from src/lib/ui/brand/ProviderLogo.svelte when it exists; a neutral dot otherwise.
  const brand = import.meta.glob("./brand/ProviderLogo.svelte", { eager: true }) as Record<string, { default: Component<{ kind: string; size?: number }> }>;
  const Logo = Object.values(brand)[0]?.default ?? null;

  let provider = $state<"claude" | "codex">("claude");
  $effect(() => {
    if (!open) return;
    provider = value.provider;
    return overlay.hold();
  });

  const rows = $derived(MODELS.filter((m) => m.provider === provider).slice(0, 4));
  /** The levels the chosen model offers ("Let Longhaul choose" picks current models: all five). */
  const support = $derived(effortSupport(value.auto ? "" : value.model, value.provider));
  const levels = $derived(support.levels);
  /** The level that runs: the choice, or the highest offered level below it (what the CLI does). */
  const running = $derived(clampEffort(value.auto ? "" : value.model, value.effort, value.provider));
  const stop = $derived(Math.max(0, levels.findIndex((l) => l.value === running)));
  const name = $derived(value.auto ? "Auto" : modelById(value.model)?.name ?? value.model);
  const word = $derived(running ? effortLevel(running).label : "");
  /** What the pill shows, in order: `work · Opus · deep` (the account only with 2 or more accounts). */
  const pillText = $derived([withAccounts && acct ? acct.label : null, name, word].filter(Boolean).join(" · "));

  function set(patch: Partial<ModelChoice>) {
    const next = { ...value, ...patch };
    // A model with fewer levels keeps the closest one it offers (the choice is kept when it has none).
    if (patch.model || patch.auto !== undefined) next.effort = clampEffort(next.auto ? "" : next.model, next.effort, next.provider) ?? next.effort;
    onapply(next);
  }
  function rowKey(e: KeyboardEvent) {
    if (e.key === "Enter") { e.preventDefault(); open = false; return; }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const list = Array.from((e.currentTarget as HTMLElement).closest(".mp")!.querySelectorAll<HTMLButtonElement>(".row"));
    const i = list.indexOf(e.target as HTMLButtonElement);
    list[(i + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length]?.focus();
  }
  function notchPointer(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const n = levels.length;
    if (!n) return;
    const i = Math.max(0, Math.min(n - 1, Math.floor(((e.clientX - r.left) / Math.max(1, r.width)) * n)));
    set({ effort: levels[i].value });
  }
  function notchKey(e: KeyboardEvent) {
    const d = e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : 0;
    if (e.key === "Enter") { e.preventDefault(); open = false; return; }
    const n = levels.length;
    if (!n) return;
    if (/^[1-9]$/.test(e.key) && Number(e.key) <= n) { e.preventDefault(); set({ effort: levels[Number(e.key) - 1].value }); return; }
    if (e.key === "Home" || e.key === "End") { e.preventDefault(); set({ effort: levels[e.key === "Home" ? 0 : n - 1].value }); return; }
    if (!d) return;
    e.preventDefault();
    set({ effort: levels[Math.max(0, Math.min(n - 1, stop + d))].value });
  }
</script>

{#snippet mark(p: string)}
  {#if Logo}<Logo kind={p} size={12} />{:else}<span class="dot" aria-hidden="true"></span>{/if}
{/snippet}

<Popover.Root bind:open>
  <Popover.Trigger {disabled}>
    {#snippet child({ props })}
      <!-- The accessible name starts with exactly the visible words, then says what the button does. -->
      <button {...props} type="button" class="pill" data-testid={testid} aria-label="{pillText}. Change {withAccounts && acct ? 'account, ' : ''}model and effort">

        {#if value.auto}<Sparkles size={11} aria-hidden="true" />{:else}{@render mark(value.provider)}{/if}
        {#if withAccounts && acct}
          {#key acct.id}<span class="morph acct" data-testid="composer-account">{acct.label}</span>{/key}
          <span class="sep" aria-hidden="true">·</span>
        {/if}
        {#key name}<span class="morph">{name}</span>{/key}
        {#if word}
          <span class="sep" aria-hidden="true">·</span>
          {#key word}<span class="morph" data-testid={effortTestid}>{word}</span>{/key}
        {/if}
      </button>
    {/snippet}
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="mp" {side} align="start" sideOffset={8} collisionPadding={12} aria-label={withAccounts ? "Account, model and effort" : "Model and effort"}>
      <div data-testid="model-picker">
        {#if withAccounts && acct}
          <button type="button" class="arow" data-testid="model-account" title={acctTitle(acct)} aria-expanded={acctOpen} aria-label="Account: {acctName(acct)}. Change account" onclick={() => (acctOpen = !acctOpen)}>
            {@render mark(acct.kind)}<span class="n">{acctName(acct)}</span>
            <ChevronDown size={12} class="chev" aria-hidden="true" />
          </button>
          {#if acctOpen}
            <div class="alist" role="radiogroup" aria-label="Account">
              {#each accounts as a (a.id)}
                {@const sel = a.id === acct.id}
                <button type="button" role="radio" aria-checked={sel} class="row" data-testid="model-account-option" title={acctTitle(a)} onkeydown={rowKey} onclick={() => pickAccount(a.id)}>
                  {@render mark(a.kind)}<span class="n">{acctName(a)}</span>
                  {#if a.signed_in === false}<span class="w">Not signed in</span>{/if}
                  {#if sel}<Check size={13} class="ck" aria-hidden="true" />{/if}
                </button>
              {/each}
              {#if accountNote}<p class="note">{accountNote}</p>{/if}
            </div>
          {/if}
        {/if}
        {#if allowed.length > 1}
          <div class="logos" role="radiogroup" aria-label="Provider">
            {#each allowed as p (p)}
              <button type="button" role="radio" aria-checked={provider === p} class:on={provider === p} aria-label={p === "claude" ? "Claude" : "Codex"} onclick={() => (provider = p)}>{@render mark(p)}</button>
            {/each}
          </div>
        {/if}
        <div role="radiogroup" aria-label="Model">
          <button type="button" role="radio" aria-checked={value.auto} class="row" data-testid="model-auto" onkeydown={rowKey} onclick={() => set({ auto: true })}>
            <Sparkles size={12} aria-hidden="true" /><span class="n">Let Longhaul choose</span>
            {#if value.auto}<Check size={13} class="ck" aria-hidden="true" />{/if}
          </button>
          {#each rows as m (m.id)}
            {@const sel = !value.auto && value.model === m.id}
            <button type="button" role="radio" aria-checked={sel} class="row" data-testid="model-card" onkeydown={rowKey} onclick={() => set({ provider: m.provider, model: m.id, auto: false })}>
              <span class="ic"></span><span class="n">{m.name}</span><span class="w">{m.word}</span>
              {#if sel}<Check size={13} class="ck" aria-hidden="true" />{/if}
            </button>
          {/each}
        </div>
        {#if levels.length}
          <div
            class="ratchet"
            role="slider"
            tabindex="0"
            aria-label="Effort"
            aria-valuemin={1}
            aria-valuemax={levels.length}
            aria-valuenow={stop + 1}
            aria-valuetext={word}
            data-testid="effort-slider"
            data-levels={levels.map((l) => l.value).join(" ")}
            style:--at={stop}
            style:--n={levels.length}
            onkeydown={notchKey}
            onpointerdown={notchPointer}
          >
            <!-- The notches are labels only: the slider takes the click by position, so nothing focusable sits inside it. -->
            {#each levels as s, i (s.value)}
              <span class="notch" class:on={i === stop} aria-hidden="true">{s.label}</span>
            {/each}
            <span class="tooth" aria-hidden="true"></span>
            {#key stop}<span class="tick" aria-hidden="true"></span>{/key}
          </div>
          <p class="say" aria-live="polite" data-testid="effort-sentence">{running ? effortLevel(running).sentence : ""}</p>
        {:else}
          <p class="say off" data-testid="effort-slider" aria-disabled="true">Effort: not offered</p>
        {/if}
        {#if support.note}<p class="why" data-testid="effort-note">{support.note}</p>{/if}
      </div>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  .pill {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 24px; padding: 0 var(--s-3) 0 var(--s-2); border-radius: 12px;
    border: 1px solid var(--border-subtle); background: var(--bg-2); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; overflow: hidden;
  }
  .pill:hover { border-color: var(--border-strong); }
  .pill:focus-visible, .row:focus-visible, .ratchet:focus-visible, .logos button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .sep { color: var(--text-3); }
  .morph { display: inline-block; animation: turn var(--dur-base) var(--ease-detent); }
  @keyframes turn { from { transform: translateY(60%); opacity: 0; } }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text-3); flex: none; }
  :global(.mp) {
    z-index: 60; width: 312px; padding: var(--s-2); background: var(--bg-2); border-radius: var(--radius-lg); box-shadow: var(--shadow-overlay);
    animation: rise var(--dur-base) var(--ease-out);
  }
  @keyframes rise { from { opacity: 0; transform: translateY(4px); } }
  .acct { max-width: 9em; overflow: hidden; text-overflow: ellipsis; color: var(--text-2); }
  .arow {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; height: 26px; padding: 0 var(--s-2); margin-bottom: var(--s-1);
    border: 0; border-bottom: 1px solid var(--border-subtle); border-radius: 0; background: none; color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
  }
  .arow:hover { color: var(--text-1); }
  .arow:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .arow .n { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1 1 auto; }
  .arow :global(.chev) { margin-left: auto; flex: none; transition: transform var(--dur-base) var(--ease-out); }
  .arow[aria-expanded="true"] :global(.chev) { transform: rotate(180deg); }
  .alist { padding-bottom: var(--s-1); margin-bottom: var(--s-1); border-bottom: 1px solid var(--border-subtle); }
  .alist .n { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 0 1 auto; }
  .note { margin: var(--s-1) var(--s-2) 0; font-size: var(--fs-12); color: var(--text-3); }
  .logos { display: flex; gap: var(--s-1); padding: 0 var(--s-1) var(--s-2); }
  .logos button { display: grid; place-items: center; width: 26px; height: 22px; border: 0; border-radius: var(--radius-sm); background: none; cursor: pointer; opacity: 0.55; }
  .logos button.on { opacity: 1; background: var(--bg-3); }
  .row {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; height: 28px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-1); font: inherit; font-size: var(--fs-13); cursor: pointer; text-align: left;
  }
  .row:hover { background: var(--bg-3); }
  .row[aria-checked="true"] { background: var(--accent-wash); }
  .ic { width: 12px; }
  .n { flex: none; }
  .w { color: var(--text-3); font-size: var(--fs-12); }
  .row :global(.ck) { margin-left: auto; color: var(--accent); }
  .ratchet {
    position: relative; display: grid; grid-template-columns: repeat(var(--n), 1fr); margin: var(--s-3) var(--s-1) 0; padding-top: 12px;
    border-top: 1px solid var(--border-subtle); border-radius: 0;
  }
  .ratchet::before { content: ""; position: absolute; left: calc(50% / var(--n)); right: calc(50% / var(--n)); top: 16px; height: 2px; background: repeating-linear-gradient(90deg, var(--bg-4) 0 6px, transparent 6px 8px); }
  .notch { position: relative; padding: 12px 0 2px; border: 0; background: none; color: var(--text-3); font: inherit; font-size: var(--fs-11); line-height: 1.25; cursor: pointer; text-align: center; user-select: none; white-space: nowrap; }
  .notch::before { content: ""; position: absolute; left: 50%; top: 1px; width: 2px; height: 8px; margin-left: -1px; background: var(--border-strong); }
  .notch.on { color: var(--text-1); }
  .tooth {
    position: absolute; top: 8px; left: calc((var(--at) + 0.5) * 100% / var(--n)); width: 12px; height: 10px; margin-left: -6px; background: var(--accent);
    clip-path: polygon(0 0, 100% 0, 50% 100%); transition: left var(--dur-slow) var(--ease-detent);
  }
  .tick { position: absolute; top: 4px; left: calc((var(--at) + 0.5) * 100% / var(--n)); width: 18px; height: 18px; margin-left: -9px; border-radius: 50%; border: 1px solid var(--accent); opacity: 0; animation: tick var(--dur-slow) var(--ease-out); pointer-events: none; }
  @keyframes tick { from { opacity: 0.7; transform: scale(0.4); } to { opacity: 0; transform: scale(1.3); } }
  .say { margin: var(--s-2) var(--s-1) var(--s-1); font-size: var(--fs-12); color: var(--text-2); min-height: 1.4em; }
  .say.off { margin-top: var(--s-3); padding-top: var(--s-2); border-top: 1px solid var(--border-subtle); color: var(--text-3); }
  .why { margin: 0 var(--s-1) var(--s-1); font-size: var(--fs-11); color: var(--text-3); }
</style>
