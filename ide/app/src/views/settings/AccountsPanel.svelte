<!-- Accounts: several sign ins of the same provider, for example Claude "work" and Claude "personal".
     Each row: the provider mark, "Claude · work" with the signed in email small and muted beside it (asked from the
     CLI when the panel opens; "Email not available" only under advanced detail), Signed in or Not signed in, usage when a chat reported it, and
     Sign in, Rename, Remove. The CLI's own login is the "Default" row and cannot be renamed or removed. Folder
     paths show only with "Show advanced detail". Each chat picks its account in the model picker. -->
<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import { onMount } from "svelte";
  import { accounts as api } from "../../lib/ipc/api";
  import type { AccountUsage, ProviderAccount } from "../../lib/ipc/gen";
  import { accounts, accountLabel, signInWords, type AccountKind } from "../../lib/state/accounts.svelte";
  import { emailWords, labelError } from "../../lib/state/accounts.logic";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { Button, Checkbox, Dialog, Input, toast } from "../../lib/ui";
  import Panel from "./Panel.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import AccountLogin from "./AccountLogin.svelte";
  import { messageOf, sv } from "./screen.svelte";

  let usage = $state.raw<AccountUsage[]>([]);
  let login = $state<ProviderAccount | null>(null);
  let loginOpen = $state(false);

  // Add / rename dialog.
  let editOpen = $state(false);
  let editing = $state<ProviderAccount | null>(null);
  let kind = $state<AccountKind>("claude");
  let name = $state("");
  let tried = $state(false);
  let saving = $state(false);
  const nameError = $derived(labelError(accounts.list, editing?.kind ?? kind, name, editing?.id));

  // Remove dialog.
  let removeOpen = $state(false);
  let removing = $state<ProviderAccount | null>(null);
  let deleteFolder = $state(true);

  onMount(() => {
    void accounts.load().then(() => {
      for (const a of accounts.list) void accounts.refreshStatus(a.id);
    });
    api.usage().then((u) => (usage = u), () => {});
  });

  function usageOf(id: string): string | null {
    const s = usage.filter((u) => u.account_id === id && u.utilization !== null).sort((a, b) => (b.utilization ?? 0) - (a.utilization ?? 0))[0];
    if (!s) return null;
    const window = s.window === "five_hour" ? "5 hour" : s.window === "seven_day" ? "weekly" : s.window.replace(/_/g, " ");
    return `${Math.round((s.utilization ?? 0) * 100)}% of the ${window} limit used`;
  }

  function openAdd(k: AccountKind = "claude") {
    sv.clearToast();
    editing = null;
    kind = k;
    name = "";
    tried = false;
    editOpen = true;
  }
  function openRename(a: ProviderAccount) {
    editing = a;
    name = a.label;
    tried = false;
    editOpen = true;
  }

  async function save() {
    tried = true;
    if (nameError) return;
    saving = true;
    try {
      if (editing) {
        await accounts.rename(editing.id, name);
        sv.flash("Saved");
        editOpen = false;
      } else {
        const a = await accounts.add(kind, name);
        editOpen = false;
        sv.flash("Saved");
        login = a;
        loginOpen = true;
      }
    } catch (e) {
      toast({ kind: "danger", title: "The account was not saved", description: messageOf(e) });
    } finally {
      saving = false;
    }
  }

  function askRemove(a: ProviderAccount) {
    removing = a;
    deleteFolder = true;
    removeOpen = true;
  }
  async function remove() {
    if (!removing) return;
    const a = removing;
    try {
      await accounts.remove(a.id, deleteFolder);
      removeOpen = false;
      toast({ kind: "success", title: `${accountLabel(a)} removed`, description: deleteFolder ? "Its sign in and chat history on this computer were deleted." : "Its folder was kept." });
    } catch (e) {
      toast({ kind: "danger", title: "The account was not removed", description: messageOf(e) });
    }
  }

  function startLogin(a: ProviderAccount) {
    login = a;
    loginOpen = true;
  }
  $effect(() => {
    if (!loginOpen && login) {
      const id = login.id;
      login = null;
      void accounts.refreshStatus(id);
    }
  });
</script>

<Panel title="Accounts" data-testid="accounts-panel">
  {#snippet actions()}
    <Button size="sm" onclick={() => openAdd("claude")} data-testid="account-add">
      {#snippet icon()}<Plus size={13} />{/snippet}
      Add account
    </Button>
  {/snippet}
  {#if accounts.error}
    <p class="state" role="alert">Could not read the accounts. {accounts.error}</p>
  {:else if accounts.list.length === 0}
    <p class="state" data-testid="accounts-empty">No provider is installed yet. Add Claude Code or Codex first.</p>
  {:else}
    <ul class="alist" role="list" aria-label="Accounts" data-testid="account-list">
      {#each accounts.list as a (a.id)}
        {@const signed = accounts.signedIn(a.id)}
        {@const used = usageOf(a.id)}
        {@const who = emailWords(accounts.email(a.id), signed, prefs.advanced)}
        {@const isDefault = a.config_dir === null}
        <li class="arow" data-testid="account-row" data-account={a.id}>
          <ProviderIcon type={a.kind === "codex" ? "codex" : "claude"} size={28} />
          <div class="who">
            <span class="top">
              <span class="name">{accountLabel(a)}</span>
              {#if who}<span class="email" class:none={!accounts.email(a.id)} data-testid="account-email" title={who}>{who}</span>{/if}
            </span>
            <span class="sub">
              <span class="dot" class:on={signed === true} class:off={signed === false} aria-hidden="true"></span>
              <span data-testid="account-status">{signInWords(signed)}</span>
              {#if isDefault}<span class="muted">· the sign in {a.kind === "codex" ? "Codex" : "Claude Code"} already uses</span>{/if}
              {#if used}<span class="muted" data-testid="account-usage">· {used}</span>{/if}
            </span>
            {#if prefs.advanced}
              <span class="adv" data-testid="account-advanced">{a.kind === "codex" ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR"} = {a.config_dir ?? "(the CLI's default folder)"} · id {a.id}</span>
            {/if}
          </div>
          <div class="acts">
            <Button size="sm" variant={signed === false ? "primary" : "ghost"} onclick={() => startLogin(a)} data-testid="account-signin">{signed === true ? "Sign in again" : "Sign in"}</Button>
            {#if !isDefault}
              <Button size="sm" variant="ghost" onclick={() => openRename(a)} data-testid="account-rename">Rename</Button>
              <Button size="sm" variant="ghost" onclick={() => askRemove(a)} data-testid="account-remove">Remove</Button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
    <p class="foot">Each chat runs on one account: pick it in the chat's model menu. A chat that hits its usage limit can continue on another account.</p>
  {/if}
</Panel>

{#if editOpen}
  <Dialog bind:open={editOpen} title={editing ? `Rename ${accountLabel(editing)}` : "Add an account"} description={editing ? undefined : "A second sign in of the same provider, for example a work account. You sign in next, in your browser."} size="sm" data-testid="account-dialog">
    <form class="form" onsubmit={(e) => { e.preventDefault(); void save(); }}>
      {#if !editing}
        <div class="kinds" role="radiogroup" aria-label="Provider">
          {#each [["claude", "Claude"], ["codex", "Codex"]] as [k, label] (k)}
            <button type="button" role="radio" aria-checked={kind === k} class:on={kind === k} onclick={() => (kind = k as AccountKind)} data-testid="account-kind-{k}">
              <ProviderIcon type={k as AccountKind} size={22} />{label}
            </button>
          {/each}
        </div>
      {/if}
      <Input label="Name" bind:value={name} placeholder="work" maxlength={40} invalid={tried && !!nameError} message={tried && nameError ? nameError : "Shown in the chat's model menu, for example Claude · work."} data-testid="account-name" />
    </form>
    {#snippet footer()}
      <Button size="sm" variant="ghost" onclick={() => (editOpen = false)}>Cancel</Button>
      <Button size="sm" variant="primary" loading={saving} onclick={save} data-testid="account-save">{editing ? "Rename" : "Add and sign in"}</Button>
    {/snippet}
  </Dialog>
{/if}

{#if removeOpen && removing}
  <Dialog bind:open={removeOpen} title="Remove {accountLabel(removing)}?" size="sm" data-testid="account-remove-dialog">
    <p class="say">Chats you start later can no longer pick it. Chats already open are not stopped.</p>
    <Checkbox bind:checked={deleteFolder} label="Also delete its sign in and chat history on this computer (cannot be undone)" data-testid="account-remove-folder" />
    {#snippet footer()}
      <Button size="sm" variant="ghost" onclick={() => (removeOpen = false)}>Cancel</Button>
      <Button size="sm" variant="danger" onclick={remove} data-testid="account-remove-confirm">Remove</Button>
    {/snippet}
  </Dialog>
{/if}

{#if login}<AccountLogin account={login} bind:open={loginOpen} />{/if}

<style>
  .state { margin: 0; padding: var(--s-4) var(--s-5); color: var(--text-2); }
  .alist { list-style: none; margin: 0; padding: 0; }
  .arow { display: flex; align-items: center; gap: var(--s-3); padding: var(--s-3) var(--s-3) var(--s-3) var(--s-5); border-bottom: 1px solid var(--border-subtle); min-width: 0; }
  .who { display: flex; flex-direction: column; gap: 2px; min-width: 0; flex: 1 1 auto; }
  .top { display: flex; align-items: baseline; gap: var(--s-2); min-width: 0; }
  .email { font-size: var(--fs-12); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; flex: 0 1 auto; }
  .email.none { font-style: italic; }
  .name { flex: none; max-width: 60%; font-weight: var(--w-strong); color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { display: flex; align-items: center; gap: var(--s-1); flex-wrap: wrap; font-size: var(--fs-12); color: var(--text-2); }
  .muted { color: var(--text-3); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text-3); flex: none; }
  .dot.on { background: var(--success); }
  .dot.off { background: var(--warn); }
  .adv { font-family: var(--font-mono); font-size: var(--fs-11, 11px); color: var(--text-3); overflow-wrap: anywhere; }
  .acts { display: flex; gap: var(--s-1); flex: none; }
  .foot { margin: 0; padding: var(--s-3) var(--s-5); font-size: var(--fs-12); color: var(--text-3); }
  .form { display: flex; flex-direction: column; gap: var(--s-3); }
  .kinds { display: flex; gap: var(--s-2); }
  .kinds button {
    display: inline-flex; align-items: center; gap: var(--s-2); height: 34px; padding: 0 var(--s-3) 0 var(--s-1); border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle); background: var(--bg-2); color: var(--text-1); font: inherit; cursor: pointer;
  }
  .kinds button.on { border-color: var(--accent); background: var(--accent-wash); }
  .kinds button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .say { margin: 0 0 var(--s-3); color: var(--text-2); }
  @media (max-width: 1100px) {
    .arow { flex-wrap: wrap; }
    .acts { width: 100%; justify-content: flex-end; }
  }
</style>
