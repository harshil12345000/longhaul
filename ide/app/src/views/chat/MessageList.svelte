<!-- The virtualized transcript. Pinned to the bottom only while the person is already there (within 48 px);
     otherwise new content collects behind a "Jump to latest" pill and the scroll position is theirs.
     In a long-horizon chat the job's cards (plan, kept, thrown away, needs you, course corrections, morning) sit
     between the chat's rows by time (lh.logic.ts). -->
<script lang="ts">
  import { VList } from "virtua/svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import Row from "./Row.svelte";
  import HeatStrip from "./HeatStrip.svelte";
  import PlanCard from "./PlanCard.svelte";
  import JobCard from "./JobCard.svelte";
  import { chats, type ChatTab } from "./chat.svelte";
  import { jobs } from "../../lib/state/jobs.svelte";
  import { isJobCard, jobCards, lastPlanTurn, mergeEntries, planStage, type Entry, type JobCard as Card } from "./lh.logic";
  import { forkBlocked, type ForkMode } from "./fork.logic";
  import { liveFrom } from "./working.logic";
  import { imagesByItem } from "./output.logic";

  let { tab, now, onrewind, onovernight, onjobrewind, onfork }: {
    tab: ChatTab; now: number; onrewind?: (userKey: string) => void; onovernight?: (turnKey: string) => void;
    onjobrewind?: (c: Extract<Card, { kind: "kept" }>) => void;
    onfork?: (userKey: string, mode: ForkMode) => void;
  } = $props();
  // Why rewind and fork are off right now (a turn or the chat's job is running), shown as the buttons' tooltip.
  const forkOff = $derived(forkBlocked({ running: tab.state.running, jobLive: tab.jobLive, hasSession: !!tab.sessionId }));
  // Rewinding to before your first message would leave nothing: that one only forks.
  const firstUser = $derived(tab.state.items.find((x) => x.kind === "user")?.key ?? null);
  // Rows after your last message while a turn runs: their thinking sits in the working indicator.
  const liveAt = $derived(liveFrom(tab.state));
  const imgs = $derived(imagesByItem(tab.state.items));
  const liveKeys = $derived(liveAt < 0 ? null : new Set(tab.state.items.slice(liveAt + 1).map((x) => x.key)));

  let list = $state<VList<Entry> | undefined>();
  let atBottom = $state(true);
  let seen = $state(0);
  const items = $derived(tab.state.items);

  // The job of this chat, its view (lists) and digest (proofs, cost). Numbers come from the jobs store.
  const job = $derived(tab.job);
  const view = $derived(job ? chats.viewOf(job.run) : null);
  const digest = $derived(job ? chats.digestOf(job.run, `${job.status}|${job.done}|${job.total}|${job.kept}|${job.thrown}|${view?.obligations.filter((o) => o.obligation.oracle.admission).length ?? 0}`) : null);
  const proposal = $derived(!job && tab.longHorizon ? lastPlanTurn(items) : null);
  const stage = $derived(planStage({ longHorizon: tab.longHorizon, hasPlan: !!proposal, runStatus: job?.runStatus ?? null }));
  const cards = $derived(job ? jobCards({
    run: job.run, view, records: jobs.records(job.run), digest, steers: tab.steers, planAt: tab.planAnchor?.at ?? null,
    created: view?.summary.created ?? job.updated, ended: job.status === "done" || job.status === "stopped",
  }) : []);
  const entries = $derived.by((): Entry[] => {
    if (job) return mergeEntries(items, (k) => tab.itemAt[k] ?? 0, cards);
    if (!proposal) return items;
    const i = items.findIndex((x) => x.key === proposal.key);
    return [...items.slice(0, i + 1), { kind: "plan", key: `plan-proposal-${proposal.key}`, at: 0 }, ...items.slice(i + 1)];
  });
  const keptFiles = $derived([...new Set(cards.flatMap((c) => (c.kind === "kept" ? c.files : [])))]);
  const unseen = $derived(atBottom ? 0 : Math.max(0, entries.length - seen));

  function pin() {
    if (!list) return;
    list.scrollTo(list.getScrollSize());
  }

  function onscroll(offset: number) {
    if (!list) return;
    const gap = list.getScrollSize() - list.getViewportSize() - offset;
    const bottom = gap <= 48;
    if (bottom !== atBottom) atBottom = bottom;
    if (bottom) seen = entries.length;
  }

  // After every transcript change (once per frame at most), keep the bottom in view if it was in view.
  $effect(() => {
    void entries;
    if (atBottom) {
      seen = entries.length;
      requestAnimationFrame(pin);
    }
  });

  function jump() {
    atBottom = true;
    seen = entries.length;
    pin();
    requestAnimationFrame(pin);
  }
</script>

<div class="wrap">
  <VList
    bind:this={list}
    data={entries}
    getKey={(it) => it.key}
    class="vlist"
    aria-label="Conversation"
    role="log"
    tabindex={0}
    {onscroll}
    onresize={() => atBottom && pin()}
  >
    {#snippet children(item: Entry)}
      {#if isJobCard(item)}
        <div class="jrow">
          {#if item.kind === "plan"}
            <PlanCard {tab} {job} {stage} turnKey={proposal?.key ?? tab.planAnchor?.turnKey ?? null} {view} {digest} />
          {:else if job}
            <JobCard {tab} {job} card={item} {digest} files={keptFiles} onrewind={(c) => onjobrewind?.(c)} />
          {/if}
        </div>
      {:else}
        <Row {item} cwd={tab.cwd} {now} trimmed={tab.trimmed.has(item.key)} onanswer={(id, d) => tab.answer(id, d)} onkeep={() => tab.toggleTrim(item.key, false)} {onrewind} {onovernight} {onfork} {forkOff} first={item.key === firstUser} live={!!liveKeys?.has(item.key)} images={imgs.get(item.key) ?? []} previews={tab.previewOpened} onpreview={(u) => tab.showPreview(u)} />
      {/if}
    {/snippet}
  </VList>
  <HeatStrip {tab} {items} onjump={(i) => { atBottom = false; const k = items[i]?.key; const at = entries.findIndex((e) => e.key === k); list?.scrollToIndex(at < 0 ? i : at, { align: "center", smooth: true }); }} />
  {#if !atBottom}
    <button type="button" class="jump" onclick={jump} data-testid="chat-jump">
      <ArrowDown size={14} aria-hidden="true" />
      {unseen > 0 ? `${unseen} new` : "Jump to latest"}
    </button>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: 1; min-height: 0; }
  .wrap :global(.vlist) { padding-bottom: var(--s-4); }
  .wrap :global(.vlist:focus-visible) { outline: 0; box-shadow: inset 0 0 0 2px var(--accent); }
  .jrow { max-width: 760px; margin: 0 auto; padding: 0 var(--s-6); }
  .jump {
    position: absolute; left: 50%; bottom: var(--s-4); transform: translateX(-50%);
    display: inline-flex; align-items: center; gap: var(--s-2); height: 28px; padding: 0 var(--s-4);
    border-radius: 14px; border: 1px solid var(--border-strong); background: var(--bg-4); color: var(--text-1);
    font: inherit; font-size: var(--fs-12); cursor: pointer; box-shadow: var(--shadow-overlay);
  }
  .jump:hover { background: var(--bg-3); }
  .jump:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
</style>
