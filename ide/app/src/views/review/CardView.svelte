<!-- One Inbox card: a plain title, what changed, the evidence (before and after, or the choices on the real screen)
     and big decision buttons. "Not quite" and "None of these" open "Tell them why". Keys are hints, not the way. -->
<script lang="ts">
  import { Button, Chip, Input, Kbd, Spinner } from "../../lib/ui";
  import Check from "@lucide/svelte/icons/check";
  import Bot from "@lucide/svelte/icons/bot";
  import ThumbsUp from "@lucide/svelte/icons/thumbs-up";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { queue } from "./queue.svelte";
  import { KIND_LABEL, awayWords, isPick, verdictWords, type Entry } from "./review.logic";
  import ImageCompare from "./ImageCompare.svelte";
  import Specimen from "../taste/Specimen.svelte";
  import { cssVars, formatValue } from "../taste/taste.logic";

  interface Props { entry: Entry; index: number; total: number }
  let { entry, index, total }: Props = $props();
  const card = $derived(entry.card);
  const note = $derived(queue.notes[card.id]);
  const before = $derived(card.options.find((o) => o.id === "before") ?? card.options[1]);
  const after = $derived(card.options.find((o) => o.id === "after") ?? card.options[0]);
  const knobId = $derived(card.kind.type === "taste_line" ? card.kind.knob : "");
  const knob = $derived(knobId ? queue.knobs.find((k) => k.id === knobId) ?? null : null);
  const direction = $derived(knobId.startsWith("direction:") ? queue.directions.find((q) => q.id === knobId.slice(10)) ?? null : null);
  const visual = $derived(!!knob || !!direction);
  const picked = $derived(entry.verdict?.type === "pick" ? entry.verdict.option : null);
  const age = $derived(awayWords((Date.now() - card.created) / 1000));
  const busy = $derived(entry.phase !== "open");
  let compare: ImageCompare | undefined = $state();
  let reasonRef: HTMLInputElement | null = $state(null);
  let miniW = $state(0);
  const NATIVE = $derived(direction ? 600 : 236);
  const miniZ = $derived(miniW ? Math.min(1, miniW / NATIVE) : 0.5);
  const miniH = $derived(direction ? 210 : 170);

  export function zoom(k: "in" | "out" | "fit" | "vp") {
    if (!compare) return;
    if (k === "in") compare.zoomIn();
    else if (k === "out") compare.zoomOut();
    else if (k === "fit") compare.fitView();
    else compare.nextViewport();
  }

  function varsFor(id: string, value: number | null): Record<string, string> {
    if (direction) return direction.directions.find((d) => d.id === id)?.vars ?? {};
    if (knob && value !== null) return cssVars(queue.knobs, { id: knob.id, value });
    return {};
  }

  $effect(() => {
    if (queue.reason && reasonRef) reasonRef.focus();
  });

  function reasonKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.ctrlKey) {
      e.preventDefault();
      queue.submitReason();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      queue.reason = null;
    }
  }
</script>

<article class="card" data-testid="review-card" data-card={card.id} data-phase={entry.phase} data-verdict={entry.verdict?.type ?? ""} aria-labelledby="rc-title">
  <header>
    <div class="meta">
      <Chip tone={card.kind.type === "provisional" ? "provisional" : "neutral"}>{KIND_LABEL[card.kind.type]}</Chip>
      <span class="pos"><b>{index + 1}</b> of {total}</span>
      {#if prefs.advanced}
        <span class="mono">{card.id}</span>
        {#if card.kind.type === "provisional" || (card.kind.type === "question" && card.kind.oid)}<span class="mono">{card.kind.oid}</span>{/if}
      {/if}
      <span class="age">{age}</span>
    </div>
    <h2 id="rc-title">{card.title}</h2>
    <p class="detail">{card.detail}</p>
    {#if note}
      <p class="judges">
        <Bot size={14} strokeWidth={1.75} aria-hidden="true" />
        <span class="tally">{note.prefer} of {note.of} AI reviewers preferred this</span>
        <span class="quote">{note.models.join(" and ")}{#if note.others.length}; {note.others.join(" and ")} preferred the old one{/if}</span>
      </p>
      {#if prefs.advanced}
        <ul class="votes" aria-label="AI reviewer detail">
          {#each note.votes as v (v.model)}<li><b>{v.model}</b> <span class="vv">{v.vote === "new" ? "new" : "old"}</span> {v.reason}</li>{/each}
        </ul>
      {/if}
    {/if}
  </header>

  {#if !isPick(card)}
    <ImageCompare bind:this={compare} left={{ label: before?.label ?? "Before", images: before?.images ?? [] }} right={{ label: after?.label ?? "After", images: after?.images ?? [] }} />
  {:else}
    <div class="options" class:visual role="radiogroup" tabindex="-1" aria-label="Choices">
      {#each card.options as o, i (o.id)}
        <button
          type="button"
          role="radio"
          class="opt"
          class:picked={picked === o.id}
          aria-checked={picked === o.id}
          data-testid="review-option"
          disabled={busy}
          onclick={() => queue.decide({ type: "pick", option: o.id })}
        >
          {#if visual}
            <span class="mini" style:height="{miniH}px" bind:clientWidth={miniW}>
              <span class="native" style:width="{NATIVE}px" style:zoom={miniZ} style:height="{miniH / miniZ}px">
                <Specimen vars={varsFor(o.id, o.value)} fragment={direction ? "page" : "card"} label={knob && o.value !== null ? `${knob.label} at ${formatValue(knob, o.value)}` : `${o.label} direction`} />
              </span>
            </span>
          {/if}
          <span class="olabel">
            <span class="otext" class:big={!visual}>{o.label}</span>
            {#if direction}<span class="osum">{direction.directions.find((d) => d.id === o.id)?.summary ?? ""}</span>{/if}
            <span class="okey"><Kbd keys={String(i + 1)} size="sm" pressed={picked === o.id || queue.flash === String(i + 1)} /></span>
          </span>
        </button>
      {/each}
    </div>
  {/if}

  {#if busy}
    <div class="decided" class:sending={entry.phase === "sending"} role="status">
      {#if entry.phase === "sending"}<Spinner size={13} /> Sending “{verdictWords(entry.verdict, card)}” to the agents
      {:else}<Check size={14} strokeWidth={2.25} aria-hidden="true" /> <b>{verdictWords(entry.verdict, card)}</b> did not reach the agents yet. <Button size="sm" variant="secondary" onclick={() => queue.send()}>Retry</Button>{/if}
    </div>
  {:else}
    <div class="decide">
      {#if !isPick(card)}
        <Button variant="primary" size="lg" onclick={() => queue.decide({ type: "accept" })} data-testid="review-accept">
          {#snippet icon()}<ThumbsUp size={16} aria-hidden="true" />{/snippet}
          Looks good
        </Button>
        <Button variant="secondary" size="lg" onclick={() => queue.askReason("reject")} data-testid="review-reject">Not quite</Button>
      {:else}
        <Button variant="secondary" size="lg" onclick={() => queue.askReason("neither")} data-testid="review-neither">
          {card.kind.type === "question" ? "Something else" : "None of these"}
        </Button>
      {/if}
      {#if !queue.reason}
        <button type="button" class="why-link" onclick={() => queue.askReason(isPick(card) ? "neither" : "reject")}>
          <MessageSquareText size={14} aria-hidden="true" /> Tell them why
        </button>
      {/if}
    </div>
    {#if queue.reason}
      <div class="reason">
        <Input
          bind:value={queue.reasonText}
          bind:ref={reasonRef}
          label={queue.reason === "reject" ? "Not quite. Tell them why (optional)" : "Tell them why (optional)"}
          placeholder={queue.reason === "reject" ? "For example: the summary card still floats too high" : "For example: all three feel too heavy"}
          onkeydown={reasonKey}
          data-testid="review-reason"
        />
        <div class="reason-acts">
          <Button variant="primary" onclick={() => queue.submitReason()} data-testid="review-reason-send">Send</Button>
          <Button variant="ghost" onclick={() => (queue.reason = null)}>Cancel</Button>
        </div>
      </div>
    {/if}
  {/if}
</article>

<style>
  .card { display: flex; flex-direction: column; gap: var(--s-4); min-width: 0; }
  header { display: flex; flex-direction: column; gap: var(--s-2); min-width: 0; }
  .meta { display: flex; align-items: center; gap: var(--s-3); font-size: var(--fs-12); color: var(--text-3); flex-wrap: wrap; }
  .pos b { color: var(--text-1); font-family: var(--font-mono); font-weight: 600; }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .age { margin-left: auto; }
  h2 { margin: 0; font-size: var(--fs-24); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); line-height: var(--lh-tight); color: var(--text-1); }
  .detail { margin: 0; color: var(--text-2); max-width: 72ch; line-height: var(--lh-prose); font-size: var(--fs-14); }
  .judges { display: flex; align-items: baseline; gap: var(--s-2); margin: 0; font-size: var(--fs-12); color: var(--text-2); min-width: 0; }
  .judges :global(svg) { align-self: center; color: var(--text-3); flex: none; }
  .tally { font-weight: var(--w-medium); color: var(--text-1); white-space: nowrap; }
  .quote { color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .votes { list-style: none; margin: 0; padding: 0 0 0 var(--s-5); display: flex; flex-direction: column; gap: 2px; font-size: var(--fs-12); color: var(--text-2); }
  .votes b { color: var(--text-1); font-weight: var(--w-medium); }
  .vv { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .decide { display: flex; align-items: center; gap: var(--s-3); flex-wrap: wrap; }
  .why-link { display: inline-flex; align-items: center; gap: var(--s-2); height: 36px; padding: 0 var(--s-3); border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); font: inherit; cursor: pointer; }
  .why-link:hover { color: var(--text-1); background: var(--bg-3); }
  .why-link:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .decided {
    display: flex; align-items: center; gap: var(--s-2); padding: var(--s-3) var(--s-4);
    border-radius: var(--radius-sm); background: color-mix(in oklch, var(--warn) 10%, transparent); color: var(--text-2);
    font-size: var(--fs-13); animation: rise var(--dur-fast) var(--ease-out) both; min-width: 0;
  }
  .decided b { color: var(--text-1); font-weight: var(--w-strong); }
  .decided.sending { background: var(--bg-2); }
  .options { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: var(--s-3); }
  .options.visual { grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); }
  .opt {
    display: flex; flex-direction: column; gap: var(--s-3); padding: var(--s-4); min-width: 0;
    text-align: left; font: inherit; color: inherit; background: var(--bg-2);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); box-shadow: var(--highlight-top); cursor: pointer;
    transition: border-color var(--dur-instant) var(--ease-out), transform var(--dur-fast) var(--ease-out);
  }
  .options.visual .opt { padding: var(--s-2) var(--s-2) var(--s-3); }
  .opt:hover:not(:disabled) { border-color: var(--border-control); transform: translateY(-1px); }
  .opt.picked { border-color: var(--accent); }
  .opt:disabled { cursor: default; }
  .opt:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .mini { display: block; border-radius: var(--radius-sm); overflow: hidden; outline: 1px solid var(--border-subtle); }
  .native { display: block; pointer-events: none; }
  .olabel { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 2px var(--s-2); align-items: center; min-width: 0; padding: 0 var(--s-1); }
  .otext { font-weight: var(--w-strong); color: var(--text-1); }
  .otext.big { font-size: var(--fs-16); line-height: var(--lh-ui); font-weight: var(--w-medium); }
  .osum { grid-column: 1; font-size: var(--fs-12); color: var(--text-2); }
  .okey { grid-column: 2; grid-row: 1; opacity: 0.7; }
  .reason { display: flex; align-items: flex-end; gap: var(--s-2); max-width: 640px; animation: rise var(--dur-fast) var(--ease-out) both; flex-wrap: wrap; }
  .reason > :global(:first-child) { flex: 1 1 280px; }
  .reason-acts { display: flex; gap: var(--s-2); }
  @keyframes rise { from { opacity: 0; transform: translateY(3px); } to { opacity: 1; transform: none; } }
</style>
