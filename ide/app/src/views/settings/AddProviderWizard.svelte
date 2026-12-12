<!-- Add a provider in three steps: pick a kind, test it with one tiny prompt, save. Longhaul never stores keys: an API
     provider holds only the NAME of the environment variable that carries the key. -->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Info from "@lucide/svelte/icons/info";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Play from "@lucide/svelte/icons/play";
  import { providers } from "../../lib/state/providers.svelte";
  import type { ProviderType } from "../../lib/state/providers.svelte";
  import { typeLabel } from "../../lib/state/providers.logic";
  import { Button, Dialog, Input, Textarea } from "../../lib/ui";
  import ProviderIcon from "./ProviderIcon.svelte";
  import Segmented from "./Segmented.svelte";
  import { sv, messageOf } from "./screen.svelte";
  import { fixHint, providerStatus } from "./settings.logic";
  import { KIND_CARDS, emptyForm, parseModelNames, toEntry, toTestSpec, validateForm } from "./wizard.logic";
  import type { Problems, WizardForm } from "./wizard.logic";
  import { TestUnavailable, testProvider } from "./providerTest.ipc";
  import type { TestResult } from "./providerTest.ipc";

  let { open = $bindable(true) }: { open?: boolean } = $props();

  type Step = 1 | 2 | 3;
  let step = $state<Step>(1);
  let kind = $state<ProviderType | null>(null);
  let form = $state<WizardForm>(emptyForm("cli"));
  let tried = $state(false);
  let running = $state(false);
  /** ok or failed with a result, "unavailable" when this version cannot run the test, null before the test. */
  let outcome = $state<{ kind: "done"; result: TestResult } | { kind: "unavailable"; message: string } | { kind: "error"; message: string } | null>(null);

  const taken = $derived(providers.list.map((p) => p.name));
  const problems = $derived<Problems>(kind ? validateForm(form, taken) : {});
  const valid = $derived(kind !== null && Object.keys(problems).length === 0);
  const have = (k: ProviderType) => providers.list.some((p) => p.type === k);
  const detected = (k: ProviderType) => sv.providers?.find((p) => p.kind === k) ?? null;
  // Problems show after the first press of Next, never on blur: a message appearing under a field would move the
  // buttons between mouse down and mouse up and swallow the click.
  const show = (field: keyof WizardForm) => (tried ? (problems[field] ?? null) : null);
  const models = $derived(parseModelNames(form.modelNames));
  const passed = $derived(outcome?.kind === "done" && outcome.result.ok);

  function pick(k: ProviderType) {
    if ((k === "claude" || k === "codex") && have(k)) return;
    kind = k;
    form = { ...emptyForm(k), name: form.name };
    tried = false;
    outcome = null;
  }

  function next() {
    if (step === 1) {
      if (!valid) {
        tried = true;
        return;
      }
      outcome = null;
      step = 2;
    } else if (step === 2 && outcome) {
      step = 3;
    }
  }
  function back() {
    if (step > 1) step = (step - 1) as Step;
  }

  async function runTest() {
    if (!kind) return;
    running = true;
    outcome = null;
    try {
      outcome = { kind: "done", result: await testProvider(toTestSpec(form)) };
    } catch (e) {
      outcome = e instanceof TestUnavailable ? { kind: "unavailable", message: e.message } : { kind: "error", message: messageOf(e) };
    } finally {
      running = false;
    }
  }

  function save() {
    if (!kind) return;
    const before = providers.snapshot();
    const entry = providers.add(toEntry(form));
    if (outcome?.kind === "done") providers.recordTest(entry.id, { ok: outcome.result.ok, at: Date.now(), message: outcome.result.ok ? (outcome.result.reply ?? "ready") : (outcome.result.error ?? undefined) });
    sv.saved(`${entry.name} added`, () => providers.restore(before));
    open = false;
  }

  const STEPS = ["Pick a kind", "Test it", "Save"];
</script>

<Dialog bind:open title="Add a provider" size="lg" description="Connect another agent to Longhaul. Nothing is saved until the last step." data-testid="provider-wizard">
  <ol class="steps" aria-label="Steps">
    {#each STEPS as label, i (label)}
      {@const n = i + 1}
      <li class:on={step === n} class:done={step > n} aria-current={step === n ? "step" : undefined}>
        <span class="n">{#if step > n}<Check size={12} strokeWidth={3} aria-hidden="true" />{:else}{n}{/if}</span>
        <span class="t">{label}</span>
      </li>
    {/each}
  </ol>

  {#if step === 1}
    <div class="kinds" role="radiogroup" aria-label="Kind of provider">
      {#each KIND_CARDS as c (c.kind)}
        {@const added = (c.kind === "claude" || c.kind === "codex") && have(c.kind)}
        {@const found = c.kind === "claude" || c.kind === "codex" ? detected(c.kind) : null}
        <button
          type="button"
          class="kind"
          class:on={kind === c.kind}
          role="radio"
          aria-checked={kind === c.kind}
          disabled={added}
          onclick={() => pick(c.kind)}
          data-testid="wizard-kind-{c.kind}"
        >
          <ProviderIcon type={c.kind} />
          <span class="ktext">
            <span class="ktitle">{c.title}</span>
            <span class="kbody">{c.body}</span>
            {#if added}<span class="kmeta">Already added</span>
            {:else if found}<span class="kmeta" class:bad={!providerStatus(found).ready}>{providerStatus(found).words}</span>{/if}
          </span>
        </button>
      {/each}
    </div>

    {#if have("claude") || have("codex")}
      <p class="note" data-testid="wizard-accounts-hint">
        <Info size={14} aria-hidden="true" />
        <span>A second Claude or Codex sign in, for example a work account, is an account, not a new provider.
          <button type="button" class="linkish" data-testid="wizard-open-accounts" onclick={() => { open = false; requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-testid="accounts-panel"]')?.scrollIntoView({ block: "start", behavior: "smooth" })); }}>Go to Accounts</button></span>
      </p>
    {/if}

    {#if kind === "claude" || kind === "codex"}
      {@const found = detected(kind)}
      <p class="note"><Info size={14} aria-hidden="true" /><span>{typeLabel(kind)} is found on this computer and uses its own sign in, so there is nothing to type. The next step checks it with one tiny prompt.</span></p>
      {#if found && fixHint(found)}
        <p class="note warn"><CircleAlert size={14} aria-hidden="true" /><span>{#each fixHint(found) ?? [] as part, i (i)}{#if part.code}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</span></p>
      {/if}
    {:else if kind === "cli"}
      <div class="form">
        <Input bind:value={form.name} label="Name" placeholder="Aider" invalid={show("name") !== null} message={show("name") ?? undefined} data-testid="wizard-name" />
        <Input bind:value={form.command} label="Command" mono placeholder="aider --yes" spellcheck={false} invalid={show("command") !== null}
          message={show("command") ?? (form.promptVia === "arg" ? "Put {prompt} where the text should go. Without it the prompt is added as the last argument." : "The command that starts the agent. The prompt is sent to it on standard input.")}
          data-testid="wizard-command" />
        <div class="field">
          <span class="lab">How it takes the prompt</span>
          <Segmented
            items={[{ value: "stdin", label: "Standard input" }, { value: "arg", label: "Command argument" }]}
            value={form.promptVia}
            label="How the command takes the prompt"
            onchange={(v) => (form.promptVia = v as "stdin" | "arg")}
            data-testid="wizard-prompt-via"
          />
        </div>
        <div class="field">
          <span class="lab">Working folder</span>
          <Segmented
            items={[{ value: "project", label: "The project folder" }, { value: "fixed", label: "A fixed folder" }]}
            value={form.cwd}
            label="Working folder"
            onchange={(v) => (form.cwd = v as "project" | "fixed")}
            data-testid="wizard-cwd"
          />
          {#if form.cwd === "fixed"}
            <Input bind:value={form.cwdPath} mono aria-label="Fixed folder" placeholder="D:/work/agents" spellcheck={false} invalid={show("cwdPath") !== null} message={show("cwdPath") ?? undefined} data-testid="wizard-cwd-path" />
          {/if}
        </div>
        <Input bind:value={form.modelFlag} label="Model flag (optional)" mono placeholder="--model" spellcheck={false} invalid={show("modelFlag") !== null}
          message={show("modelFlag") ?? "If the command can choose a model, type the flag it uses. Longhaul adds it with the model you pick."} data-testid="wizard-model-flag" />
        {#if form.modelFlag.trim()}
          <Textarea bind:value={form.modelNames} label="Model names (optional)" mono rows={3} placeholder={"sonnet\ngpt-4o"} spellcheck={false} message="One per line. The first is the default." data-testid="wizard-models" />
        {/if}
      </div>
      <p class="note"><Info size={14} aria-hidden="true" /><span>Longhaul reads whatever the command prints as plain text. Tool steps and other structured events are not available for this kind of agent.</span></p>
    {:else if kind === "api"}
      <div class="form">
        <Input bind:value={form.name} label="Name" placeholder="Local Llama" invalid={show("name") !== null} message={show("name") ?? undefined} data-testid="wizard-name" />
        <Input bind:value={form.baseUrl} label="Base address" mono placeholder="https://api.example.com/v1" spellcheck={false} invalid={show("baseUrl") !== null} message={show("baseUrl") ?? "The address before /chat/completions."} data-testid="wizard-base-url" />
        <Textarea bind:value={form.modelNames} label="Model names" mono rows={3} placeholder={"llama-3.1-70b\nllama-3.1-8b"} spellcheck={false} invalid={show("modelNames") !== null} message={show("modelNames") ?? "One per line. The first is the default."} data-testid="wizard-models" />
        <Input bind:value={form.keyEnv} label="Name of the environment variable that holds the key" mono placeholder="OPENAI_API_KEY" spellcheck={false} autocomplete="off" invalid={show("keyEnv") !== null} message={show("keyEnv") ?? undefined} data-testid="wizard-key-env">
          {#snippet icon()}<KeyRound size={14} aria-hidden="true" />{/snippet}
        </Input>
      </div>
      <p class="note"><KeyRound size={14} aria-hidden="true" /><span>Longhaul never stores keys. It reads the key from that variable in your environment when it talks to the API, so type only the name, not the key.</span></p>
    {:else}
      <p class="quiet">Pick one to continue.</p>
    {/if}
  {:else if step === 2}
    <div class="test">
      <p class="lead">Longhaul sends one tiny prompt ("Reply with the single word ready") through {kind === "cli" || kind === "api" ? form.name.trim() : typeLabel(kind as ProviderType)} and shows what comes back.</p>
      <div><Button variant={outcome ? "secondary" : "primary"} loading={running} onclick={runTest} data-testid="wizard-test">
        {#snippet icon()}<Play size={14} />{/snippet}
        {outcome ? "Test again" : "Run the test"}
      </Button></div>
      {#if outcome}
        <div class="result" class:ok={passed} class:bad={outcome.kind === "error" || (outcome.kind === "done" && !outcome.result.ok)} role="status" data-testid="wizard-test-result">
          {#if outcome.kind === "done" && outcome.result.ok}
            <Check size={16} strokeWidth={2.25} aria-hidden="true" />
            <div>
              <p class="rt">It answered in {(outcome.result.took_ms / 1000).toFixed(1)} s.</p>
              {#if outcome.result.reply}<p class="reply">{outcome.result.reply}</p>{/if}
            </div>
          {:else if outcome.kind === "done"}
            <CircleAlert size={16} aria-hidden="true" />
            <div>
              <p class="rt">It did not answer.</p>
              <p class="why">{outcome.result.error ?? "The test failed."} You can go back and fix the details, or save it anyway and fix it later.</p>
            </div>
          {:else if outcome.kind === "unavailable"}
            <Info size={16} aria-hidden="true" />
            <div><p class="rt">The test could not run here.</p><p class="why">{outcome.message}</p></div>
          {:else}
            <CircleAlert size={16} aria-hidden="true" />
            <div><p class="rt">The test did not run.</p><p class="why">{outcome.message}</p></div>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    {@const e = toEntry(form)}
    <dl class="review" data-testid="wizard-review">
      <div><dt>Name</dt><dd>{e.name}</dd></div>
      <div><dt>Kind</dt><dd>{typeLabel(e.type)}</dd></div>
      {#if e.cli}
        <div><dt>Command</dt><dd class="mono">{e.cli.command}</dd></div>
        <div><dt>Prompt</dt><dd>{e.cli.promptVia === "stdin" ? "Standard input" : "Command argument"}</dd></div>
        <div><dt>Runs in</dt><dd>{e.cli.cwd === "fixed" ? e.cli.cwdPath : "The project folder"}</dd></div>
        {#if e.cli.modelFlag}<div><dt>Model flag</dt><dd class="mono">{e.cli.modelFlag}</dd></div>{/if}
      {/if}
      {#if e.api}
        <div><dt>Address</dt><dd class="mono">{e.api.baseUrl}</dd></div>
        <div><dt>Key variable</dt><dd class="mono">{e.api.keyEnv}</dd></div>
      {/if}
      {#if models.length > 0 && e.type !== "claude" && e.type !== "codex"}<div><dt>Models</dt><dd class="mono">{models.join(", ")}</dd></div>{/if}
      <div><dt>Test</dt><dd class:okc={passed}>{outcome?.kind === "done" ? (outcome.result.ok ? "Passed" : "Failed") : outcome?.kind === "unavailable" ? "Not available yet" : "Not run"}</dd></div>
    </dl>
    <p class="note"><Info size={14} aria-hidden="true" /><span>You can turn it off, choose the projects it is used in and make it the default for a role from the list afterwards.</span></p>
  {/if}

  {#snippet footer()}
    <Button onclick={() => (open = false)} data-testid="wizard-cancel">Cancel</Button>
    {#if step > 1}<Button onclick={back} data-testid="wizard-back">Back</Button>{/if}
    {#if step < 3}
      <Button variant="primary" onclick={next} disabled={step === 1 ? kind === null : outcome === null} data-testid="wizard-next">Next</Button>
    {:else}
      <Button variant="primary" onclick={save} data-testid="wizard-save">{outcome?.kind === "done" && !outcome.result.ok ? "Save anyway" : "Save provider"}</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .steps { list-style: none; display: flex; gap: var(--s-5); margin: 0 0 var(--s-5); padding: 0; }
  .steps li { display: flex; align-items: center; gap: var(--s-2); color: var(--text-3); font-size: var(--fs-12); font-weight: var(--w-medium); }
  .steps li.on { color: var(--text-1); }
  .n { display: inline-flex; align-items: center; justify-content: center; width: 18px; height: 18px; border-radius: 50%; border: 1px solid var(--border-control); font-family: var(--font-mono); font-size: var(--fs-11); }
  .on .n { background: var(--accent); border-color: var(--accent); color: var(--accent-ink); }
  .done .n { background: var(--bg-4); border-color: var(--border-strong); color: var(--text-1); }
  .kinds { display: grid; grid-template-columns: repeat(auto-fit, minmax(230px, 1fr)); gap: var(--s-3); }
  .kind { display: flex; align-items: flex-start; gap: var(--s-4); padding: var(--s-4); text-align: left; background: var(--bg-1); border: 1px solid var(--border-strong); border-radius: var(--radius-md); cursor: pointer; color: inherit; transition: border-color var(--dur-instant) var(--ease-out), background var(--dur-instant) var(--ease-out); }
  .kind:hover:not(:disabled) { border-color: var(--border-control); background: var(--bg-3); }
  .kind.on { border-color: var(--accent); background: var(--accent-wash); }
  .kind:disabled { cursor: default; opacity: 0.6; }
  .ktext { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .ktitle { color: var(--text-1); font-weight: var(--w-strong); }
  .kbody { color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-ui); text-wrap: pretty; }
  .kmeta { margin-top: var(--s-1); font-size: var(--fs-11); font-weight: var(--w-medium); color: var(--success); }
  .kmeta.bad { color: var(--warn); }
  .form { display: flex; flex-direction: column; gap: var(--s-4); margin-top: var(--s-5); }
  .field { display: flex; flex-direction: column; align-items: flex-start; gap: var(--s-2); }
  .field :global(.field) { align-self: stretch; }
  .lab { font-size: var(--fs-12); color: var(--text-2); font-weight: var(--w-medium); }
  .note { display: flex; align-items: flex-start; gap: var(--s-3); margin: var(--s-5) 0 0; color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); text-wrap: pretty; }
  .note :global(svg) { flex: none; margin-top: 3px; color: var(--info); }
  .note.warn :global(svg) { color: var(--warn); }
  .linkish { padding: 0; border: 0; background: none; color: var(--accent); font: inherit; cursor: pointer; text-decoration: underline; text-underline-offset: 2px; }
  .linkish:focus-visible { outline: 0; box-shadow: var(--focus-ring); border-radius: 2px; }
  .note code { font-family: var(--font-mono); padding: 1px var(--s-2); border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-1); }
  .quiet { color: var(--text-3); margin: var(--s-5) 0 0; }
  .test { display: flex; flex-direction: column; gap: var(--s-4); }
  .lead { margin: 0; color: var(--text-2); line-height: var(--lh-prose); text-wrap: pretty; }
  .result { display: flex; align-items: flex-start; gap: var(--s-3); padding: var(--s-4); border: 1px solid var(--border-strong); border-radius: var(--radius-md); background: var(--bg-1); color: var(--text-2); }
  .result.ok { border-color: color-mix(in oklch, var(--success) 50%, transparent); }
  .result.ok :global(svg) { color: var(--success); }
  .result.bad { border-color: color-mix(in oklch, var(--danger) 50%, transparent); }
  .result.bad :global(svg) { color: var(--danger); }
  .result :global(svg) { flex: none; margin-top: 2px; }
  .rt { margin: 0; color: var(--text-1); font-weight: var(--w-medium); }
  .reply { margin: var(--s-2) 0 0; padding: var(--s-2) var(--s-3); background: var(--bg-3); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); }
  .why { margin: var(--s-1) 0 0; line-height: var(--lh-prose); text-wrap: pretty; }
  .review { display: grid; grid-template-columns: 1fr; margin: 0; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-1); }
  .review > div { display: flex; gap: var(--s-5); padding: var(--s-3) var(--s-4); border-top: 1px solid var(--border-subtle); min-width: 0; }
  .review > div:first-child { border-top: 0; }
  .review dt { width: 96px; flex: none; color: var(--text-3); font-size: var(--fs-12); }
  .review dd { margin: 0; color: var(--text-1); min-width: 0; overflow-wrap: anywhere; }
  .review dd.mono { font-family: var(--font-mono); font-size: var(--fs-12); }
  .review dd.okc { color: var(--success); }
</style>
