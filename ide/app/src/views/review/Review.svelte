<!-- Inbox: things that need your decision, one card at a time, with big buttons. Keys stay
     as a quiet shortcut: A looks good, R not quite, N none of these, 1 to 9 pick, J and K move, Ctrl+Enter
     resends anything that did not go through; V, =, - and 0 drive the screenshot compare. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { Button, EmptyState, Kbd, Skeleton, overlay } from "../../lib/ui";
  import SidebarSlot from "../../lib/shell/SidebarSlot.svelte";
  import { app } from "../../lib/state/app.svelte";
  import { queue } from "./queue.svelte";
  import { GROUP_LABEL, groupOf, isPick, keyAction, plural } from "./review.logic";
  import CardView from "./CardView.svelte";
  import QueueList from "./QueueList.svelte";
  import MorningDigest from "./MorningDigest.svelte";
  import TrustLedger from "./TrustLedger.svelte";

  let view: CardView | undefined = $state();
  onMount(() => { queue.load(); });

  const cur = $derived(queue.current);
  const pick = $derived(cur ? isPick(cur.card) : false);

  function editable(t: EventTarget | null): boolean {
    const el = t as HTMLElement | null;
    return !!el && (el.isContentEditable || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.tagName === "INPUT");
  }

  function onKey(e: KeyboardEvent) {
    if (app.activeView !== "review" || overlay.open || app.paletteOpen || app.shortcutsOpen) return;
    if (queue.status !== "ready" || e.altKey || e.metaKey) return;
    if (editable(e.target) && !(e.ctrlKey && e.key === "Enter")) return;
    if (!e.ctrlKey) {
      const zoomKey = ({ "=": "in", "+": "in", "-": "out", "0": "fit", v: "vp", V: "vp" } as Record<string, "in" | "out" | "fit" | "vp">)[e.key];
      if (zoomKey && cur && !pick) {
        e.preventDefault();
        view?.zoom(zoomKey);
        return;
      }
    }
    const a = keyAction(cur?.card ?? null, e.key, e.ctrlKey);
    if (!a) return;
    if (cur?.phase === "sending" && a.type !== "move") return;
    e.preventDefault();
    queue.pulse(e.ctrlKey ? "send" : e.key.toLowerCase());
    switch (a.type) {
      case "accept": queue.decide({ type: "accept" }); break;
      case "reason": queue.askReason(a.verdict); break;
      case "pick": queue.decide({ type: "pick", option: a.option }); break;
      case "move": queue.moveBy(a.by); break;
      case "undo": break;
      case "send": queue.send(); break;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<SidebarSlot view="review" title="Inbox">
  {#if queue.status === "ready" && queue.list.length}
    <QueueList />
  {:else if queue.status === "loading"}
    <div class="side-pad"><Skeleton lines={6} /></div>
  {:else}
    <p class="side-note">{queue.status === "error" ? "The Inbox did not load." : "Nothing waiting."}</p>
  {/if}
</SidebarSlot>

<div class="review">
  {#if queue.status === "error"}
    <EmptyState tone="error" title="Could not load your Inbox" body="{queue.error || 'The backend did not answer.'} Nothing was decided or sent." data-testid="review-error">
      {#snippet actions()}<Button variant="primary" onclick={() => queue.load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if queue.status === "loading"}
    <div class="pad"><Skeleton lines={7} /></div>
  {:else if queue.list.length === 0}
    <EmptyState title="Nothing needs you right now" body="When an agent needs your OK, a style pick or an answer, it shows up here. The agents keep working on everything else." data-testid="review-empty">
      {#snippet actions()}<Button variant="secondary" onclick={() => app.open("taste")}>Look at your style</Button>{/snippet}
      {#if queue.done}<p class="done-note">{plural(queue.done, "decision")} sent this session.</p>{/if}
    </EmptyState>
  {:else}
    <div class="scroll">
      <header class="top">
        <h1>Inbox</h1>
        <p>Things that need your decision. {plural(queue.open, "card")} waiting, most useful first.</p>
      </header>
      <!-- One digest, from the jobs store; it hides itself when there is nothing to tell. -->
      {#if queue.sinceOpen}<MorningDigest />{/if}
      <TrustLedger />
      {#if cur}
        <h2 class="group">{GROUP_LABEL[groupOf(cur.card)]}</h2>
        {#key cur.card.id}
          <div class="slide" style:--dir={queue.dir}>
            <CardView bind:this={view} entry={cur} index={queue.at} total={queue.list.length} />
          </div>
        {/key}
      {/if}
    </div>

    <footer class="hints" aria-label="Keyboard shortcuts">
      <span class="k">Keys</span>
      {#if cur && cur.phase === "open"}
        {#if !pick}
          <span class="h"><Kbd keys="A" size="sm" pressed={queue.flash === "a"} /> looks good</span>
          <span class="h"><Kbd keys="R" size="sm" pressed={queue.flash === "r"} /> not quite</span>
        {:else}
          <span class="h"><Kbd keys="1" size="sm" /><span class="to">to</span><Kbd keys={String(Math.min(9, cur.card.options.length))} size="sm" /> pick</span>
          <span class="h"><Kbd keys="N" size="sm" pressed={queue.flash === "n"} /> none of these</span>
        {/if}
      {/if}
      <span class="h nav"><Kbd keys="J" size="sm" pressed={queue.flash === "j"} /><Kbd keys="K" size="sm" pressed={queue.flash === "k"} /> next and previous</span>
      <span class="grow"></span>
      {#if queue.staged}
        <Button variant="secondary" size="sm" loading={queue.sending} onclick={() => queue.send()} data-testid="review-send">
          Retry {queue.staged}
          {#snippet trailing()}<Kbd keys="Ctrl+Enter" size="sm" />{/snippet}
        </Button>
      {:else if queue.done}
        <span class="count" aria-live="polite">{plural(queue.done, "decision")} sent</span>
      {/if}
    </footer>
  {/if}
</div>

<style>
  .review { display: flex; flex-direction: column; min-height: 100%; min-width: 0; container-type: inline-size; }
  .review > :global(.empty) { margin: auto; }
  .pad { padding: var(--s-5); }
  .side-pad { padding: var(--s-4); }
  .side-note { margin: 0; padding: var(--s-3) var(--s-4); font-size: var(--fs-12); color: var(--text-3); }
  .done-note { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .scroll { flex: 1; display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-5) var(--s-6) var(--s-6); min-width: 0; }
  .top h1 { margin: 0; font-size: var(--fs-24); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); }
  .top p { margin: var(--s-1) 0 0; color: var(--text-2); }
  .grow { flex: 1; }
  .group { margin: var(--s-2) 0 calc(-1 * var(--s-2)); font-size: var(--fs-11); font-weight: var(--w-strong); letter-spacing: var(--tracking-caps); text-transform: uppercase; color: var(--text-3); }
  .slide { animation: slide var(--dur-fast) var(--ease-out) both; min-width: 0; }
  @keyframes slide { from { opacity: 0; transform: translateX(calc(var(--dir) * 14px)); } to { opacity: 1; transform: none; } }
  .hints {
    position: sticky; bottom: 0; z-index: 1;
    display: flex; align-items: center; gap: var(--s-4); min-width: 0; min-height: 40px;
    padding: var(--s-2) var(--s-6);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-0);
    font-size: var(--fs-12); color: var(--text-3);
  }
  .k { font-size: var(--fs-11); letter-spacing: var(--tracking-caps); text-transform: uppercase; }
  .h { display: inline-flex; align-items: center; gap: var(--s-1); white-space: nowrap; }
  .to { color: var(--text-3); }
  .nav { gap: 2px; }
  .count { white-space: nowrap; }
  @container (max-width: 640px) { .nav, .k { display: none; } }
</style>
