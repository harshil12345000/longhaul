<!-- The usage left on the right of the status bar: "Claude 62% left" with a tiny bar; the reset time and the other
     providers are in the tooltip. With two or more accounts it names the active chat's account. It reads jobs.usage,
     the same source as the session card. Never hidden: the status bar drops folder and branch first. -->
<script lang="ts">
  import type { ProviderState } from "../ipc/gen";
  import { app } from "../state/app.svelte";
  import { accounts } from "../state/accounts.svelte";
  import { jobs } from "../state/jobs.svelte";
  import { Meter, Tooltip } from "../ui";
  import { activeProvider, formatReset, usageTooltip } from "./quota.logic";
  import { statusUsage } from "./statusUsage.logic";

  let { now }: { now: number } = $props();

  const active = $derived<ProviderState | null>(activeProvider(app.providers, app.settings?.providers.default_chat_model ?? ""));

  // The active chat's account, only when there are two or more (the chat store loads with the chat view).
  type ChatsLike = { active: { key: string; sessionId: string | null; cwd: string } | null };
  let chats = $state<ChatsLike | null>(null);
  $effect(() => {
    if (!accounts.show || chats) return;
    import("../../views/chat/chat.svelte").then((m) => (chats = m.chats as unknown as ChatsLike)).catch(() => {});
  });
  const account = $derived.by(() => {
    if (!accounts.show) return null;
    const t = chats?.active;
    const id = t ? accounts.current(t.key, t.sessionId, t.cwd) : null;
    return id ? accounts.label(id) : null;
  });

  const u = $derived(
    statusUsage({
      usage: jobs.usage,
      provider: active?.provider ?? null,
      account,
      reset: formatReset(jobs.usage?.resetsAt ?? null, now).text,
      health: active?.health.type ?? "ready",
    }),
  );
  const others = $derived(
    app.providers
      .filter((p) => p !== active)
      .flatMap((p) => p.quota.map((q) => usageTooltip(p.provider, q, now))),
  );
  const tip = $derived(u ? [u.tooltip, ...others].join("\n") : "");
</script>

{#if u}
  <Tooltip text={tip} side="top">
    {#snippet trigger(props)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (focusable so keyboard users can open the tooltip) -->
      <span {...props} class="usage" tabindex="0" role="group" aria-label={tip} data-testid="status-usage">
        <span class="pill" data-testid="quota-pill-{active?.provider ?? jobs.usage?.provider ?? 'claude'}">
          <span class="name" title={u.label}>{u.label}</span>
          {#if u.left !== null}
            <Meter value={u.left} tone="neutral" estimated={u.estimated} width={32} label="Usage left" />
            <span class="num" class:low={u.low}>{u.words}</span>
          {:else}
            <span class="muted">{u.words}</span>
          {/if}
        </span>
      </span>
    {/snippet}
  </Tooltip>
{/if}

<style>
  .usage { display: inline-flex; align-items: center; height: 100%; flex: none; border-radius: var(--radius-xs); cursor: default; }
  .usage:hover { background: var(--bg-3); }
  .usage:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .pill { display: inline-flex; align-items: center; gap: var(--s-2); padding: 0 var(--s-2); white-space: nowrap; }
  .name { color: var(--text-2); max-width: 140px; overflow: hidden; text-overflow: ellipsis; }
  .num { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-1); }
  .num.low { color: var(--warn); }
  .muted { color: var(--text-3); }
</style>
