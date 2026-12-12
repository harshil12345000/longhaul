<!-- The app frame: titlebar, rail, sidebar, main tabs and view, dock, status bar, and the overlays. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Tooltip as TooltipPrimitive } from "bits-ui";
  import { app } from "../state/app.svelte";
  import { projects } from "../state/projects.svelte";
  import { jobs } from "../state/jobs.svelte";
  import { browser, settings as settingsApi } from "../ipc/api";
  import { isTauri, on } from "../ipc/index";
  import { overlay, Skeleton, Toaster, toast } from "../ui";
  import { failedView, loadView, loadViews, viewById } from "./registry";
  import { viewState } from "./viewState.svelte";
  import ViewError from "./ViewError.svelte";
  import { EmptyState, Button } from "../ui";
  import Titlebar from "./Titlebar.svelte";
  import Rail from "./Rail.svelte";
  import Sidebar from "./Sidebar.svelte";
  import SidebarToggle from "./SidebarToggle.svelte";
  import Tour from "../tour/Tour.svelte";
  import { slide } from "svelte/transition";
  import ProjectIconDialog from "./ProjectIconDialog.svelte";
  import Dock from "./Dock.svelte";
  import StatusBar from "./StatusBar.svelte";
  import CommandPalette from "./CommandPalette.svelte";
  import ShortcutSheet from "./ShortcutSheet.svelte";
  import { installShortcuts } from "./keyboard";

  // The sidebar opens and closes in 140 ms, and at once under reduced motion (system or Settings).
  function quick(): number {
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches || document.documentElement.dataset.motion === "reduce";
    return reduce ? 0 : 140;
  }

  const mainViews = $derived(viewState.list.filter((v) => v.placement !== "dock"));
  let fatal = $state<string | null>(null);

  function routeFromHash(): boolean {
    const id = decodeURIComponent(location.hash.slice(1).split("?")[0]);
    if (!id) return false;
    const v = viewById(id);
    if (!v && !failedView(id)) return false;
    app.open(v?.id ?? id);
    return true;
  }

  interface NotificationTarget {
    kind: "chat" | "job";
    id: string;
  }
  function openTarget(t: NotificationTarget) {
    const chatOfJob = t.kind === "job" ? jobs.chatForJob(t.id) : null;
    if (chatOfJob) {
      // A job lives in its chat: open the chat (the chat shows the job there).
      app.activeRun = t.id;
      openTarget({ kind: "chat", id: chatOfJob });
    } else if (t.kind === "job") {
      app.activeRun = t.id;
      if (viewById("runs")) app.open("runs");
    } else {
      if (viewById("chat")) app.open("chat");
      // The chat view listens for this and selects the chat.
      window.dispatchEvent(new CustomEvent("longhaul:open-chat", { detail: { id: t.id } }));
    }
  }

  async function start() {
    // Show the view in the URL as soon as its own chunk is in; the rest keep loading.
    const wanted = decodeURIComponent(location.hash.slice(1).split("?")[0]);
    const first = wanted
      ? loadView(wanted).then((ok) => {
          if (ok && app.openTabs.length === 0) routeFromHash();
        })
      : Promise.resolve();
    try {
      // The other views load after the wanted one, so they do not compete with it for the first paint.
      await Promise.all([first.then(() => loadViews()), app.boot()]);
    } catch (e) {
      fatal = e instanceof Error ? e.message : String(e);
      return;
    }
    projects.ensureLoaded();
    if (!routeFromHash() && app.openTabs.length === 0) app.open(app.defaultView());
    if (app.bootError) {
      toast({
        kind: "danger",
        title: "Could not reach the Longhaul backend",
        description: "Settings and runs did not load. Nothing was changed.",
        duration: 0,
        action: { label: "Retry", run: () => start() },
      });
    } else if (app.projectError) {
      toast({ kind: "danger", title: "Could not open the project", description: app.projectError, duration: 0 });
    }
  }

  onMount(() => {
    start();
    const offKeys = installShortcuts();
    const onHash = () => routeFromHash();
    window.addEventListener("hashchange", onHash);
    const mq = matchMedia("(prefers-color-scheme: light)");
    const onScheme = () => app.applyAppearance();
    mq.addEventListener("change", onScheme);
    const offs: Array<() => void> = [];
    on<void>("app://palette", () => (app.paletteOpen = true)).then((u: () => void) => offs.push(u), () => {});
    // Clicking an OS notification opens what it was about. The backend emits this event with the
    // target it was given when the notification was sent (needs the notify payload, see the V2-shell report).
    on<NotificationTarget>("app://notification-click", openTarget).then((u: () => void) => offs.push(u), () => {});
    settingsApi.onChanged((s) => {
      app.settings = s;
      app.applyAppearance();
    }).then((u) => offs.push(u), () => {});
    return () => {
      offKeys();
      window.removeEventListener("hashchange", onHash);
      mq.removeEventListener("change", onScheme);
      offs.forEach((u) => u());
    };
  });

  // One count per fact: the Inbox badge is the jobs store's Needs you number, the same number the
  // digest, the sidebar, Home and the job header show.
  jobs.start();
  $effect(() => {
    const n = jobs.totals.needsYou;
    untrack(() => app.setBadge("review", n));
  });

  // A dialog belongs to the page that opened it. When the page changes, open dialogs close (Escape
  // goes to the topmost one, which closes it and gives focus back).
  let lastView = "";
  $effect(() => {
    const v = app.activeView;
    if (lastView && v !== lastView) {
      untrack(() => {
        const n = overlay.count;
        for (let i = 0; i < n; i++) document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      });
    }
    lastView = v;
  });

  // "(2) Longhaul": things waiting in the Inbox show in the window title too.
  $effect(() => {
    const n = app.badges.review ?? 0;
    const title = n > 0 ? `(${n}) Longhaul` : "Longhaul";
    document.title = title;
    if (isTauri) import("@tauri-apps/api/window").then((w) => w.getCurrentWindow().setTitle(title)).catch(() => {});
  });

  // A native child webview draws above the DOM: hide it while any overlay is open.
  let nativeHidden = false;
  $effect(() => {
    const hide = overlay.open || app.paletteOpen;
    if (hide === nativeHidden) return;
    nativeHidden = hide;
    browser.show("browser-main", !hide).catch(() => {});
  });
</script>

{#if fatal}
  <div class="fatal" data-testid="fatal-error">
    <EmptyState tone="error" title="Longhaul could not start" body={fatal}>
      {#snippet actions()}<Button variant="primary" onclick={() => location.reload()}>Reload</Button>{/snippet}
    </EmptyState>
  </div>
{:else}
<TooltipPrimitive.Provider delayDuration={500} skipDelayDuration={1000}>
  <div class="shell">
    <Titlebar />
    <Rail />
    {#if app.sidebarOpen}
      <div class="side" transition:slide={{ axis: "x", duration: quick() }}><Sidebar /></div>
    {:else}
      <div class="side stub" data-testid="sidebar-stub"><SidebarToggle /></div>
    {/if}
    <div class="center">
      <main class="main" data-testid="main" aria-label={viewById(app.activeView)?.title ?? "Main"}>
        {#if app.openTabs.length === 0}
          <div class="loading"><Skeleton lines={4} /></div>
        {/if}
        {#each mainViews as v (v.id)}
          {#if app.openTabs.includes(v.id)}
            <div class="view" hidden={app.activeView !== v.id} data-view={v.id}>
              <svelte:boundary onerror={(e) => console.error(`[longhaul] view "${v.id}" crashed:`, e)}>
                <v.component />
                {#snippet failed(error, reset)}
                  <ViewError name={v.title} error={error instanceof Error ? error.message : String(error)} retry={reset} />
                {/snippet}
              </svelte:boundary>
            </div>
          {/if}
        {/each}
        {#each viewState.failed as f (f.id)}
          {#if app.openTabs.includes(f.id)}
            <div class="view" hidden={app.activeView !== f.id} data-view={f.id}><ViewError name={f.id} error={f.error} /></div>
          {/if}
        {/each}
      </main>
      {#if app.dockView}<Dock />{/if}
    </div>
    <StatusBar />
  </div>
  <CommandPalette />
  <ShortcutSheet />
  <ProjectIconDialog />
  <Tour />
  <Toaster />
</TooltipPrimitive.Provider>
{/if}

<style>
  .shell {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    grid-template-rows: var(--titlebar-height) minmax(0, 1fr) var(--statusbar-height);
    grid-template-areas: "title title title" "rail side center" "status status status";
    height: 100vh;
    width: 100vw;
    min-width: 0;
    background: var(--bg-0);
    color: var(--text-1);
    user-select: none;
  }
  .side { grid-area: side; display: flex; min-height: 0; }
  .stub {
    width: 36px;
    flex-direction: column;
    align-items: center;
    padding-top: calc((var(--tabstrip-height) - var(--control-height) + 6px) / 2);
    background: var(--bg-1);
    border-right: 1px solid var(--border-subtle);
  }
  .center { grid-area: center; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bg-1); }
  .main { position: relative; flex: 1; min-height: 0; min-width: 0; overflow: hidden; }
  .view { position: absolute; inset: 0; overflow: auto; display: flex; flex-direction: column; }
  .view[hidden] { display: none; }
  .fatal { height: 100vh; display: flex; background: var(--bg-1); }
  .loading { padding: var(--s-8); max-width: 520px; }
</style>
