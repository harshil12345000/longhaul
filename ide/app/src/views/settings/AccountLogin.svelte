<!-- Sign in to one provider account: a small terminal running the CLI's own login with only that account's folder
     set. The person finishes in their browser; the app never sees a password or token. When the terminal ends, or
     on Check, the sign in state is asked from the CLI again. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { FitAddon } from "@xterm/addon-fit";
  import { accounts as api, term as termApi } from "../../lib/ipc/api";
  import { accounts, accountLabel } from "../../lib/state/accounts.svelte";
  import type { ProviderAccount } from "../../lib/ipc/gen";
  import { Button, Dialog } from "../../lib/ui";

  let { account, open = $bindable(true) }: { account: ProviderAccount; open?: boolean } = $props();

  let host = $state<HTMLDivElement | null>(null);
  let termId: string | null = null;
  let ended = $state(false);
  let failed = $state<string | null>(null);
  let checking = $state(false);
  const signedIn = $derived(accounts.signedIn(account.id) === true);
  const command = $derived(account.kind === "codex" ? "codex login" : "claude auth login");

  async function check() {
    checking = true;
    await accounts.refreshStatus(account.id);
    await accounts.load();
    checking = false;
  }

  // The dialog renders its body a moment after this component mounts, so start once the box exists.
  let started = false;
  $effect(() => {
    if (!host || started) return;
    started = true;
    const box = host;
    return untrack(() => start(box));
  });

  function start(host: HTMLDivElement): () => void {
    const t = new Terminal({ fontSize: 12, lineHeight: 1.2, cursorBlink: true, convertEol: false, scrollback: 1000, minimumContrastRatio: 4.5, fontFamily: '"Commit Mono", "Cascadia Mono", Consolas, monospace' });
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.open(host);
    try {
      fit.fit();
    } catch {
      /* not laid out yet */
    }
    Object.defineProperty(host, "xterm", { value: t, configurable: true });
    t.onData((d) => {
      if (termId && !ended) termApi.write(termId, d).catch(() => {});
    });
    let disposed = false;
    api
      .login(
        account.id,
        t.cols,
        t.rows,
        (bytes) => {
          const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes as ArrayBuffer | number[]);
          t.write(data, () => {
            if (termId) termApi.ack(termId, data.byteLength).catch(() => {});
          });
        },
        () => {
          ended = true;
          void check();
        },
      )
      .then((info) => {
        if (disposed) termApi.close(info.term_id).catch(() => {});
        else termId = info.term_id;
      })
      .catch((e) => (failed = e instanceof Error ? e.message : String(e)));
    t.focus();
    return () => {
      disposed = true;
      if (termId && !ended) termApi.close(termId).catch(() => {});
      t.dispose();
    };
  }
</script>

<Dialog bind:open title="Sign in to {accountLabel(account)}" description="Finish the sign in in your browser. Longhaul never sees your password." size="lg" data-testid="account-login">
  {#if failed}
    <p class="err" role="alert" data-testid="account-login-error">{failed}</p>
    <p class="hint">You can also run <code>{command}</code> in a terminal yourself.</p>
  {:else}
    <div class="box"><div class="term" bind:this={host} data-testid="account-login-terminal"></div></div>
    <p class="hint">If nothing happens, type <code>{command}</code> and press Enter.</p>
  {/if}
  {#snippet footer()}
    <span class="state" data-testid="account-login-state">{signedIn ? "Signed in" : ended ? "Not signed in yet" : "Waiting for the sign in"}</span>
    <Button size="sm" loading={checking} onclick={check} data-testid="account-login-check">Check</Button>
    <Button size="sm" variant="primary" onclick={() => (open = false)} data-testid="account-login-done">{signedIn ? "Done" : "Close"}</Button>
  {/snippet}
</Dialog>

<style>
  .box { position: relative; height: 260px; border-radius: var(--radius-sm); border: 1px solid var(--border-subtle); background: var(--bg-1); overflow: hidden; }
  .term { position: absolute; inset: var(--s-2); }
  .hint { margin: var(--s-2) 0 0; font-size: var(--fs-12); color: var(--text-2); }
  .err { margin: 0; color: var(--danger); }
  code { font-family: var(--font-mono); font-size: var(--fs-12); background: var(--bg-3); padding: 0 4px; border-radius: 3px; }
  .state { margin-right: auto; font-size: var(--fs-12); color: var(--text-2); }
</style>
