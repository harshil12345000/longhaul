<!-- EndBar: what to do with finished work, in plain words. "Copy branch name", "Open a PR" (only when the
     GitHub command line tool is installed: sends the branch, opens the PR, then shows its link) and "Throw it away"
     (asks first with the branch and the amount of work, then waits 8 s with Undo before it deletes).
     Once the branch has a PR, a second line shows its live state ("PR #12 · 2 of 3 checks passing · review requested")
     with links to each failing check and a Refresh button. It asks GitHub again every 60 s, only while the bar is on
     screen and the window has focus. There is no merge button: the owner merges on GitHub.
     Used by ChangesPane; the job page can mount it too: `<EndBar root branch commits paths />`. -->
<script module lang="ts">
  import { ship } from "./ship.ipc";
  import { THROW_AWAY_DELAY_MS } from "./ship.logic";

  /** PR links by "root|branch", kept for the app session so the link survives closing the panel. */
  const prLinks = $state<Record<string, string>>({});
  /** Deletes waiting out their Undo window, by "root|branch". Module scope, so closing the pane does not cancel them. */
  const pendingDeletes = $state<Record<string, true>>({});
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

  function scheduleDelete(root: string, branch: string, done: (err: unknown) => void) {
    const key = `${root}|${branch}`;
    pendingDeletes[key] = true;
    timers.set(
      key,
      setTimeout(async () => {
        timers.delete(key);
        delete pendingDeletes[key];
        try {
          await ship.branchDelete(root, branch);
          done(null);
        } catch (e) {
          done(e);
        }
      }, THROW_AWAY_DELAY_MS),
    );
  }
  function cancelDelete(root: string, branch: string): boolean {
    const key = `${root}|${branch}`;
    const t = timers.get(key);
    if (!t) return false;
    clearTimeout(t);
    timers.delete(key);
    delete pendingDeletes[key];
    return true;
  }
</script>

<script lang="ts">
  import { git, system } from "../../lib/ipc/api";
  import { Button, Dialog, IconButton, toast } from "../../lib/ui";
  import Copy from "@lucide/svelte/icons/copy";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import GitPullRequest from "@lucide/svelte/icons/git-pull-request";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import GitMerge from "@lucide/svelte/icons/git-merge";
  import GitPullRequestClosed from "@lucide/svelte/icons/git-pull-request-closed";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { ghInfo, plainError, type GhInfo, type PrStatus } from "./ship.ipc";
  import { PR_POLL_MS, failingChecks, prBlock, prBody, prGlyph, prSummary, prTitle, shouldPollPr, throwAwayBlock, throwAwayText } from "./ship.logic";

  interface Props {
    /** Project folder the branch lives in. */
    root: string;
    /** The branch to act on. Defaults to the branch checked out in `root`. */
    branch?: string | null;
    /** The branch checked out in `root`, when the caller already knows it (saves a git call). */
    current?: string | null;
    /** How many commits the work has, when the caller knows it. Otherwise the bar uses git's "ahead" count, if any. */
    commits?: number | null;
    /** Changed files, listed in the PR text. */
    paths?: string[];
    /** Called after the branch was deleted. */
    ondeleted?: (branch: string) => void;
  }
  let { root, branch, current, commits, paths = [], ondeleted }: Props = $props();

  let gh = $state<GhInfo | null>(null);
  let head = $state<{ branch: string | null; ahead: number; subject: string | null } | null>(null);
  let sending = $state(false);
  let confirmOpen = $state(false);

  $effect(() => {
    ghInfo().then((g) => (gh = g));
  });
  // The checked out branch, its "ahead" count and the newest commit subject (for the PR title).
  $effect(() => {
    const r = root;
    void current;
    if (!r) return;
    let live = true;
    Promise.all([git.status(r), git.log(r, 1).catch(() => [])]).then(
      ([s, l]) => live && (head = { branch: s.branch, ahead: s.ahead, subject: l[0]?.subject ?? null }),
      () => live && (head = { branch: null, ahead: 0, subject: null }),
    );
    return () => (live = false);
  });

  const checkedOut = $derived(current ?? head?.branch ?? null);
  const target = $derived(branch ?? checkedOut);
  const key = $derived(`${root}|${target}`);
  const pending = $derived(Boolean(target && pendingDeletes[key]));
  const prWhy = $derived(prBlock(target, gh));
  const throwWhy = $derived(throwAwayBlock(target, checkedOut));
  const count = $derived(commits ?? (head && target === checkedOut && head.ahead > 0 ? head.ahead : null));

  // ---- PR and CI status: read only, through `gh pr view`. ----
  let pr = $state<PrStatus | null>(null);
  let prErr = $state<string | null>(null);
  let prLoading = $state(false);
  let prAt = 0;
  let prSeq = 0;
  let barEl = $state<HTMLElement | null>(null);
  let seen = $state(true);
  let focused = $state(typeof document === "undefined" ? true : document.hasFocus());
  /** gh is there and not known to be signed out, and the branch could have a PR. */
  const canAsk = $derived(Boolean(gh?.installed && gh.logged_in !== false && target && target !== "main" && target !== "master"));
  const glyph = $derived(pr ? prGlyph(pr) : null);
  const summary = $derived(pr ? prSummary(pr) : "");
  const failing = $derived(pr ? failingChecks(pr) : { shown: [], more: 0 });
  const prLink = $derived(target ? (prLinks[key] ?? (pr?.url || undefined)) : undefined);

  async function refreshPr() {
    if (!canAsk || !target) return;
    const seq = ++prSeq;
    const r = root;
    const b = target;
    prLoading = true;
    try {
      const s = await ship.prStatus(r, b);
      if (seq !== prSeq) return;
      pr = s;
      prErr = null;
    } catch (e) {
      if (seq !== prSeq) return;
      prErr = plainError(e);
    } finally {
      if (seq === prSeq) {
        prLoading = false;
        prAt = Date.now();
      }
    }
  }

  // A new branch or folder: forget the old PR and ask once.
  $effect(() => {
    void key;
    if (!canAsk) return;
    prSeq++;
    pr = null;
    prErr = null;
    void refreshPr();
  });
  // Seen on screen, and the window focused.
  $effect(() => {
    const el = barEl;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((es) => (seen = es.some((e) => e.isIntersecting)));
    io.observe(el);
    return () => io.disconnect();
  });
  $effect(() => {
    const onFocus = () => (focused = true);
    const onBlur = () => (focused = false);
    const onVis = () => (focused = document.visibilityState === "visible" && document.hasFocus());
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onVis);
    };
  });
  // Every 60 s while an open PR is on screen and the window has focus; a stale line catches up when it comes back.
  $effect(() => {
    if (!shouldPollPr({ visible: seen, focused, state: pr?.state ?? null })) return;
    if (Date.now() - prAt >= PR_POLL_MS) void refreshPr();
    const t = setInterval(() => void refreshPr(), PR_POLL_MS);
    return () => clearInterval(t);
  });

  async function copyBranch() {
    if (!target) return toast({ kind: "danger", title: "No branch to copy", description: "This folder is not on a branch." });
    try {
      await navigator.clipboard.writeText(target);
      toast({ kind: "success", title: "Branch name copied", description: target });
    } catch {
      toast({ kind: "danger", title: "Could not copy", description: target });
    }
  }

  async function openPr() {
    if (!target || prWhy) return;
    const b = target;
    const k = key;
    sending = true;
    try {
      await ship.pushBranch(root, b);
      const url = await ship.prCreate(root, b, prTitle(b, b === checkedOut ? head?.subject : null), prBody(paths));
      // No toast: the button itself turns into "See the PR", and a toast would cover the bar for 5 s.
      prLinks[k] = url;
      void refreshPr();
    } catch (e) {
      toast({ kind: "danger", title: "Could not open a PR", description: plainError(e), duration: 0 });
    } finally {
      sending = false;
    }
  }

  function openLink(url: string) {
    system.openExternal(url).catch(() => window.open(url, "_blank", "noopener"));
  }

  function throwAway() {
    confirmOpen = false;
    if (!target || throwWhy) return;
    const b = target;
    const r = root;
    scheduleDelete(r, b, (err) => {
      if (err) toast({ kind: "danger", title: `Could not throw away ${b}`, description: plainError(err), duration: 0 });
      else {
        toast({ kind: "success", title: `Threw away ${b}` });
        ondeleted?.(b);
      }
    });
    toast({
      kind: "info",
      title: `Throwing away ${b}`,
      description: `In ${THROW_AWAY_DELAY_MS / 1000} seconds.`,
      duration: THROW_AWAY_DELAY_MS,
      action: { label: "Undo", run: () => cancelDelete(r, b) && toast({ kind: "success", title: `Kept ${b}` }) },
    });
  }
</script>

<footer class="endbar" data-testid="end-bar" bind:this={barEl}>
  <span class="branch" title={target ?? undefined}><GitBranch size={12} aria-hidden="true" /><span class="bname">{target ?? "this branch"}</span></span>
  <div class="acts">
    <Button size="sm" variant="ghost" onclick={copyBranch} data-testid="end-copy-branch">{#snippet icon()}<Copy size={13} />{/snippet}Copy branch name</Button>
    {#if gh?.installed}
      {#if prLink}
        <Button size="sm" onclick={() => openLink(prLink)} title={prLink} data-testid="end-pr-link">{#snippet icon()}<ExternalLink size={13} />{/snippet}See the PR</Button>
      {:else}
        <Button size="sm" loading={sending} disabled={Boolean(prWhy) || pending} title={prWhy ?? "Send this work to GitHub and open a PR"} onclick={openPr} data-testid="end-open-pr">{#snippet icon()}<GitPullRequest size={13} />{/snippet}Open a PR</Button>
      {/if}
    {/if}
    <Button
      size="sm"
      variant="ghost"
      class="danger-text"
      disabled={Boolean(throwWhy) || pending || sending}
      title={pending ? "Already on its way out. Use Undo in the message." : (throwWhy ?? "Delete this work from this computer")}
      onclick={() => (confirmOpen = true)}
      data-testid="end-throw-away">{#snippet icon()}<Trash2 size={13} />{/snippet}Throw it away</Button>
  </div>
  {#if canAsk && (pr || prErr)}
    <div class="pr" data-testid="end-pr-status" data-state={prErr ? "error" : glyph} aria-live="polite">
      {#if pr}
        <span class="glyph g-{glyph}" aria-hidden="true">
          {#if glyph === "merged"}<GitMerge size={13} />{:else if glyph === "closed"}<GitPullRequestClosed size={13} />{:else if glyph === "failing"}<CircleX size={13} />{:else if glyph === "pending"}<CircleDashed size={13} />{:else if glyph === "passing"}<CircleCheck size={13} />{:else}<GitPullRequest size={13} />{/if}
        </span>
        <span class="ptext" title={summary} data-testid="end-pr-summary">{summary}</span>
        {#if failing.shown.length || failing.more}
          <span class="fails">
            {#each failing.shown as c (c.name + c.url)}
              <button type="button" class="chk" title="Open the {c.name} check on GitHub" onclick={() => c.url && openLink(c.url)} data-testid="end-pr-check"><CircleX size={11} aria-hidden="true" /><span class="cname">{c.name}</span></button>
            {/each}
            {#if failing.more}
              <button type="button" class="chk more" title="See every check on GitHub" onclick={() => pr && openLink(`${pr.url}/checks`)} data-testid="end-pr-checks-more">{failing.shown.length ? `${failing.more} more failing` : `${failing.more} failing`}</button>
            {/if}
          </span>
        {/if}
      {:else}
        <span class="glyph g-error" aria-hidden="true"><CircleX size={13} /></span>
        <span class="ptext err" title={prErr ?? undefined} data-testid="end-pr-error">{prErr}</span>
      {/if}
      <IconButton size="sm" label={prLoading ? "Checking GitHub" : "Refresh the PR status"} disabled={prLoading} onclick={() => void refreshPr()} data-testid="end-pr-refresh" class={prLoading ? "spinning" : ""}><RefreshCw size={13} /></IconButton>
    </div>
  {/if}
</footer>

<Dialog bind:open={confirmOpen} title="Throw this work away?" size="sm" data-testid="end-throw-confirm">
  <p class="body">{target ? throwAwayText(target, count) : ""}</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (confirmOpen = false)}>Keep it</Button>
    <Button variant="danger" onclick={throwAway} data-testid="end-throw-confirm-go">Throw it away</Button>
  {/snippet}
</Dialog>

<style>
  .endbar { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1) var(--s-3); min-height: 40px; padding: var(--s-1) var(--s-3) var(--s-1) var(--s-4); flex: none; border-top: 1px solid var(--border-subtle); background: var(--bg-1); container: endbar / inline-size; }
  .branch { flex: 1 1 120px; min-width: 0; display: inline-flex; align-items: center; gap: var(--s-1); color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-11); }
  .bname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acts { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: var(--s-1); margin-left: auto; }
  .acts :global(.danger-text:not(:disabled)) { color: var(--danger); }
  .pr { flex: 1 0 100%; min-width: 0; display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1) var(--s-2); font-size: var(--fs-12); color: var(--text-2); }
  .glyph { display: inline-flex; flex: none; }
  .g-passing, .g-merged { color: var(--success); }
  .g-failing, .g-error { color: var(--danger); }
  .g-pending { color: var(--info); }
  .g-closed, .g-none { color: var(--text-3); }
  .ptext { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ptext.err { color: var(--text-2); }
  .fails { display: inline-flex; flex-wrap: wrap; align-items: center; gap: var(--s-1); min-width: 0; }
  .chk { display: inline-flex; align-items: center; gap: 4px; max-width: 180px; padding: 1px var(--s-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: transparent; color: var(--text-2); font: inherit; font-size: var(--fs-11); cursor: pointer; }
  .chk :global(svg) { color: var(--danger); flex: none; }
  .chk:hover { background: var(--bg-2); color: var(--text-1); }
  .chk:focus-visible { outline: 2px solid var(--focus, var(--accent)); outline-offset: 1px; }
  .chk.more { color: var(--text-3); }
  .cname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pr :global(.spinning svg) { animation: endbar-spin 1s linear infinite; }
  @keyframes endbar-spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .pr :global(.spinning svg) { animation: none; } }
  .body { margin: 0; color: var(--text-2); line-height: var(--lh-prose); overflow-wrap: anywhere; }
</style>
