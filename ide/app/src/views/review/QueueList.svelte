<!-- The queue in the sidebar, most informative first. A diamond waits for you, a check is decided (not sent),
     a spinner is on its way to the kernel. J and K move. -->
<script lang="ts">
  import { Spinner, StatusGlyph } from "../../lib/ui";
  import Check from "@lucide/svelte/icons/check";
  import { queue } from "./queue.svelte";
  import { GROUP_LABEL, KIND_LABEL, groupOf, verdictWords } from "./review.logic";
</script>

<div class="q">
  <p class="sum"><span class="n">{queue.list.length}</span> {queue.list.length === 1 ? "card" : "cards"}, most useful first</p>
  <ul data-testid="review-queue" aria-label="Inbox">
    {#each queue.list as e, i (e.card.id)}
      {#if i === 0 || groupOf(queue.list[i - 1].card) !== groupOf(e.card)}
        <li class="gh">{GROUP_LABEL[groupOf(e.card)]}</li>
      {/if}
      <li>
        <button
          type="button"
          class="row"
          class:cur={i === queue.at}
          aria-current={i === queue.at ? "true" : undefined}
          data-testid="queue-row"
          data-verdict={e.verdict?.type ?? ""}
          data-phase={e.phase}
          onclick={() => queue.go(i)}
        >
          <span class="g">
            {#if e.phase === "sending"}<Spinner size={12} />
            {:else if e.phase === "staged"}<Check size={13} strokeWidth={2.25} aria-label="Decided" />
            {:else}<StatusGlyph status="needs_you" size={11} />{/if}
          </span>
          <span class="txt">
            <span class="title" title={e.card.title}>{e.card.title}</span>
            <span class="sub">{e.phase === "open" ? KIND_LABEL[e.card.kind.type] : e.phase === "sending" ? `Sending: ${verdictWords(e.verdict, e.card)}` : `Not sent: ${verdictWords(e.verdict, e.card)}`}</span>
          </span>
          <span class="prio" aria-label="Usefulness {Math.round(e.card.priority * 100)} of 100" title="How much your answer helps, for the time it takes">
            <span style:width="{Math.round(e.card.priority * 100)}%"></span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .sum { margin: 0; padding: 0 var(--s-4) var(--s-3); font-size: var(--fs-12); color: var(--text-3); }
  .n { font-family: var(--font-mono); color: var(--text-1); }
  ul { list-style: none; margin: 0; padding: 0 var(--s-2); display: flex; flex-direction: column; gap: 1px; }
  .gh { padding: var(--s-3) var(--s-2) var(--s-1); font-size: var(--fs-11); font-weight: var(--w-strong); letter-spacing: var(--tracking-caps); text-transform: uppercase; color: var(--text-3); }
  .row {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr) 22px;
    gap: var(--s-2);
    align-items: start;
    width: 100%;
    padding: var(--s-2) var(--s-2) var(--s-2) var(--s-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row:hover { background: var(--bg-3); }
  .row.cur { background: var(--bg-4); }
  .row:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .g { display: flex; align-items: center; justify-content: center; height: 18px; color: var(--success); }
  .txt { display: flex; flex-direction: column; min-width: 0; }
  .title { font-size: var(--fs-13); color: var(--text-1); line-height: var(--lh-ui); display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .row[data-phase="staged"] .title { color: var(--text-2); }
  .sub { font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row[data-phase="staged"] .sub { color: var(--success); }
  .prio { margin-top: 7px; height: 3px; border-radius: 2px; background: var(--bg-4); overflow: hidden; }
  .prio span { display: block; height: 100%; background: var(--text-3); }
</style>
