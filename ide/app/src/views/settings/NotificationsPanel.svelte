<script lang="ts">
  import Send from "@lucide/svelte/icons/send";
  import { app } from "../../lib/state/app.svelte";
  import { Button, toast } from "../../lib/ui";
  import { system } from "../../lib/ipc/api";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import SettingText from "./SettingText.svelte";
  import { messageOf } from "./screen.svelte";
  import { getPath } from "./defaults";
  import { validateHttpUrl } from "./settings.logic";
  import { WebhookUnavailable, testWebhook } from "./webhook.ipc";

  const PATHS = ["notifications.needs_you", "notifications.run_finished", "notifications.provider_limit", "notifications.sound"];
  let sending = $state(false);

  async function test() {
    sending = true;
    try {
      await system.notify("Longhaul", "This is a test. Notifications are working.");
      toast({ kind: "success", title: "Test notification sent", description: "If you do not see it, check that Windows allows notifications for Longhaul." });
    } catch (e) {
      toast({ kind: "danger", title: "Could not send a notification", description: messageOf(e) });
    } finally {
      sending = false;
    }
  }

  // Phone ping: the address is a setting; the test posts one short message through the backend.
  const hook = $derived(String(getPath(app.settings, "notifications.webhook_url") ?? ""));
  let hooking = $state(false);
  let hookResult = $state<{ ok: boolean; text: string } | null>(null);

  async function testHook() {
    hooking = true;
    hookResult = null;
    try {
      const r = await testWebhook(hook);
      hookResult = r.ok
        ? { ok: true, text: r.status ? `Sent. The address answered ${r.status}.` : "Sent." }
        : { ok: false, text: r.error ?? (r.status ? `The address answered ${r.status}.` : "The message was not delivered.") };
    } catch (e) {
      hookResult = { ok: false, text: e instanceof WebhookUnavailable ? e.message : messageOf(e) };
    } finally {
      hooking = false;
    }
  }
</script>

<Section group="notifications">
  <Panel>
    {#each PATHS as path (path)}
      <Row id={path}><SettingSwitch {path} testid="setting-{path}" /></Row>
    {/each}
    <Row id="notifications.webhook_url" wide>
      <SettingText path="notifications.webhook_url" mono placeholder="https://ntfy.sh/your-topic" validate={validateHttpUrl} testid="notify-webhook" />
      {#snippet below()}
        <div class="hook">
          <p class="warn">Treat the address like a password: anyone who has it can read these messages.</p>
          <div class="acts">
            {#if hookResult}<span class="res" class:bad={!hookResult.ok} role="status" data-testid="notify-webhook-result">{hookResult.text}</span>{/if}
            <Button size="sm" loading={hooking} disabled={!hook} onclick={testHook} data-testid="notify-webhook-test">
              {#snippet icon()}<Send size={13} />{/snippet}
              Send a test
            </Button>
          </div>
        </div>
      {/snippet}
    </Row>
    <Row id="notifications.test">
      <Button size="sm" loading={sending} onclick={test} data-testid="notify-test">
        {#snippet icon()}<Send size={13} />{/snippet}
        Show one now
      </Button>
    </Row>
  </Panel>
</Section>

<style>
  .hook { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--s-3) var(--s-5); }
  .warn { margin: 0; flex: 1 1 220px; font-size: var(--fs-12); color: var(--text-3); text-wrap: pretty; }
  .acts { display: flex; align-items: center; gap: var(--s-3); }
  .res { font-size: var(--fs-12); color: var(--success); }
  .res.bad { color: var(--danger); }
</style>
