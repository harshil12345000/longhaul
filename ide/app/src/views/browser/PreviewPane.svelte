<!-- PreviewPane: the built-in browser, size agnostic (360 px and up). Mounted in a chat's right panel
     (`placement="panel"`, `chatId`, `initialUrl`) and as the full Browser page (`placement="page"`).
     Dev servers that this chat's terminals print show as one click suggestions.
     The built-in browser. The page itself is a native child webview (label "browser-main") placed over the
     `frame` placeholder: its bounds follow the placeholder through a ResizeObserver, at most once per frame.
     A native pane draws above the DOM, so it hides while the view is not showing, while any overlay
     (palette, menu, dialog) is open and while a splitter is dragged. The start page and the error pages are
     DOM, drawn in the placeholder while the pane is hidden. -->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { browser, system } from "../../lib/ipc/api";
  import type { BrowserNav } from "../../lib/ipc/gen";
  import { app } from "../../lib/state/app.svelte";
  import { Button, EmptyState, IconButton, Kbd, overlay } from "../../lib/ui";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import X from "@lucide/svelte/icons/x";
  import Lock from "@lucide/svelte/icons/lock";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Globe from "@lucide/svelte/icons/globe";
  import Server from "@lucide/svelte/icons/server";
  import House from "@lucide/svelte/icons/house";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import History from "@lucide/svelte/icons/history";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import {
    FRAME_REFUSED, displayUrl, frameWidth, hostOf, isLocal, move, normalizeAddress, paneLabel, pushRecent, security, visit,
    type History as Hist, type Site,
  } from "./browser.logic";
  import { browserRequests, devServers } from "./nav.svelte";
  import Zap from "@lucide/svelte/icons/zap";
  // Claude uses this browser (per chat switch), pick an element or annotate a screenshot to quote.
  import MousePointerClick from "@lucide/svelte/icons/mouse-pointer-click";
  import Highlighter from "@lucide/svelte/icons/highlighter";
  import Bot from "@lucide/svelte/icons/bot";
  import ShieldQuestion from "@lucide/svelte/icons/shield-question-mark";
  import { toast } from "../../lib/ui";
  import { browserAgent, toolWords } from "../../lib/state/browserAgent.svelte";
  import { composerRefs } from "../../lib/state/composerRefs.svelte";
  import { annotationRef, chipLabel, elementRef, MAX_REFS, pageName, type PickedElement } from "../../lib/state/composerRefs.logic";
  import Annotator from "./Annotator.svelte";

  interface Props {
    /** First page to load (otherwise the home page when it is a local dev server, else the start page). */
    initialUrl?: string;
    chatId?: string;
    placement?: "page" | "panel";
    /** Panel only: whether the pane is showing. The native pane also hides when the placeholder has no size. */
    visible?: boolean;
  }
  let { initialUrl, chatId, placement = "panel", visible: visibleProp }: Props = $props();

  const uid = $props.id();
  // svelte-ignore state_referenced_locally
  // Every pane label must start with "browser-": the backend refuses any other (it was "preview-..." for the
  // chat panel and the Taste Lab, so their pane never opened in the real app).
  const LABEL = paneLabel(placement, uid);
  const RECENT_KEY = "longhaul.browser.recent";
  const PRESETS: Array<{ id: number | "fill"; label: string }> = [
    { id: "fill", label: "Fill" }, { id: 390, label: "390" }, { id: 768, label: "768" }, { id: 1280, label: "1280" },
  ];

  type Phase = "starting" | "start" | "page" | "error" | "fatal";
  let phase = $state<Phase>("starting");
  let opened = $state(false);
  let fatal = $state("");
  let pageError = $state("");
  let url = $state("");
  let title = $state<string | null>(null);
  let loading = $state(false);
  let input = $state("");
  let editing = $state(false);
  let hist = $state.raw<Hist>({ entries: [], index: -1 });
  let pendingMove = 0;
  let preset = $state<number | "fill">("fill");
  let stageW = $state(0);
  let stageH = $state(0);
  let dragging = $state(false);
  let recent = $state.raw<Site[]>(readRecent());
  let stage: HTMLDivElement | undefined = $state();
  let frame: HTMLDivElement | undefined = $state();
  let address: HTMLInputElement | undefined = $state();

  const searchUrl = $derived(app.settings?.browser.search_url ?? "https://duckduckgo.com/?q=%s");
  const homeUrl = $derived(app.settings?.browser.home_url ?? "");
  const sec = $derived(security(url));
  const width = $derived(frameWidth(preset, stageW));
  const canBack = $derived(hist.index > 0);
  const canForward = $derived(hist.index >= 0 && hist.index < hist.entries.length - 1);
  const active = $derived(placement === "page" ? app.activeView === "browser" : (visibleProp ?? true));
  let annotating = $state(false);
  const paneVisible = $derived(
    active && opened && phase === "page" && stageW > 0 && stageH > 0 && !overlay.open && !app.paletteOpen && !dragging && !annotating,
  );
  const mine = (req: { chatId?: string } | null) => !!req && (placement === "page" ? !req.chatId : req.chatId === chatId);
  const servers = $derived(devServers.for(chatId).filter((s) => s.url.replace(/\/$/, "") !== url.replace(/\/$/, "")));

  function readRecent(): Site[] {
    try {
      const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
      return Array.isArray(v) ? v.filter((s) => s && typeof s.url === "string").slice(0, 8) : [];
    } catch {
      return [];
    }
  }
  function remember(site: Site) {
    recent = pushRecent(recent, site);
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(recent));
    } catch {
      /* storage blocked */
    }
  }

  function bounds() {
    const r = frame?.getBoundingClientRect();
    return { x: Math.round(r?.left ?? 0), y: Math.round(r?.top ?? 0), width: Math.round(r?.width ?? 0), height: Math.round(r?.height ?? 0) };
  }

  // One setBounds per animation frame at most.
  let raf = 0;
  function syncBounds() {
    if (raf || !opened) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      if (opened && frame) browser.setBounds(LABEL, bounds()).catch(() => {});
    });
  }

  async function start() {
    phase = "starting";
    fatal = "";
    await tick();
    try {
      await browser.open(LABEL, "about:blank", bounds());
      opened = true;
    } catch (e) {
      phase = "fatal";
      fatal = e instanceof Error ? e.message : String(e);
      return;
    }
    phase = "start";
  }

  // First page once the pane and the settings are ready: a pending request, or the home page when it is a
  // local dev server. Otherwise the start page stays.
  let booted = false;
  $effect(() => {
    if (booted || !opened || !app.settings) return;
    booted = true;
    untrack(() => {
      const req = browserRequests.pending;
      const first = (mine(req) ? req?.url : undefined) ?? initialUrl ?? (isLocal(homeUrl) ? homeUrl : "");
      if (first) navigate(first);
    });
  });

  async function navigate(target: string) {
    if (!opened) return;
    phase = "page";
    pageError = "";
    url = target;
    title = null;
    input = displayUrl(target);
    loading = true;
    await tick();
    syncBounds();
    try {
      await browser.navigate(LABEL, target);
    } catch (e) {
      loading = false;
      phase = "error";
      pageError = e instanceof Error ? e.message : String(e);
    }
  }

  function go(raw: string) {
    const target = normalizeAddress(raw, searchUrl);
    if (!target) return;
    address?.blur();
    navigate(target);
  }

  function act(action: "back" | "forward" | "reload" | "stop") {
    if (action === "back" || action === "forward") {
      if (phase !== "page") {
        // From an error or the start page, back returns to the last page that loaded.
        if (action === "back" && hist.index >= 0) navigate(hist.entries[hist.index]);
        return;
      }
      pendingMove = action === "back" ? -1 : 1;
    }
    if (action === "reload" && phase === "error") return navigate(url);
    browser.action(LABEL, action).catch(() => {});
  }

  function home() {
    phase = "start";
    loading = false;
    url = "";
    title = null;
    input = "";
  }

  function onNav(n: BrowserNav) {
    if (n.label !== LABEL || n.url === "about:blank") return;
    // Claude loaded a page while the start or error page showed: show it.
    if (agentOn && (phase === "start" || phase === "error") && n.loading && n.url !== url) {
      phase = "page";
      pageError = "";
    }
    if (phase !== "page" && phase !== "starting") return;
    if (n.url !== url) picked = null;
    url = n.url;
    loading = n.loading;
    if (n.title !== null) title = n.title;
    if (!editing) input = displayUrl(n.url);
    if (!n.loading) {
      hist = pendingMove ? move(hist, pendingMove) : visit(hist, n.url);
      pendingMove = 0;
      remember({ url: n.url, title: n.title ?? hostOf(n.url), at: Date.now() });
    }
  }

  // ---- Claude uses this browser ----
  const agentOn = $derived(browserAgent.isOn(chatId));
  const asks = $derived(browserAgent.asksFor(chatId));
  const lastUse = $derived(chatId ? browserAgent.last[chatId] : undefined);
  const BANNER_MS = 20_000;
  let now = $state(Date.now());
  const using = $derived(agentOn && !!lastUse && now - lastUse.at < BANNER_MS);
  // One timer per tool call, only to take the banner down 20 s after the last one; none while idle.
  $effect(() => {
    const at = lastUse?.at;
    if (!at) return;
    now = Date.now();
    const left = BANNER_MS - (now - at);
    if (left <= 0) return;
    const t = setTimeout(() => (now = Date.now()), left + 50);
    return () => clearTimeout(t);
  });
  const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function toggleAgent() {
    if (!chatId) return;
    const want = !agentOn;
    try {
      await browserAgent.set(chatId, LABEL, want);
      toast(want
        ? { title: "Claude can use this browser", description: "From your next message in this chat. Sites other than local servers are asked about first." }
        : { title: "Claude no longer uses this browser" });
    } catch (e) {
      toast({ kind: "danger", title: "Could not change that", description: errText(e) });
    }
  }
  function stopAgent() {
    if (chatId) browserAgent.set(chatId, LABEL, false).catch(() => {});
  }

  // ---- Pick an element to quote ----
  type PickPoll = { active: boolean; result: PickedElement | null; cancelled: boolean };
  let picking = $state(false);
  let picked = $state.raw<PickedElement | null>(null);
  let pickedPng = $state<string | undefined>();
  let pollTimer = 0;

  async function startPick() {
    if (phase !== "page" || picking || annotating) return;
    picked = null;
    pickedPng = undefined;
    try {
      await browser.page(LABEL, "pick_start");
      picking = true;
      poll();
    } catch (e) {
      toast({ kind: "danger", title: "Cannot pick from this page", description: errText(e) });
    }
  }
  // Polled only while picking: one call every 250 ms until the person clicks or cancels.
  function poll() {
    clearTimeout(pollTimer);
    if (!picking) return;
    pollTimer = window.setTimeout(async () => {
      try {
        const r = await browser.page<PickPoll>(LABEL, "pick_poll");
        if (r.result) {
          picking = false;
          picked = r.result;
          pickedPng = await browser.capture(LABEL, r.result.rect, 640).catch(() => undefined);
        } else if (!r.active) picking = false;
        else poll();
      } catch {
        picking = false;
      }
    }, 250);
  }
  function cancelPick() {
    if (!picking) return;
    picking = false;
    clearTimeout(pollTimer);
    browser.page(LABEL, "pick_stop").catch(() => {});
  }
  function quote() {
    if (!picked) return;
    if (!composerRefs.add(elementRef(picked, pickedPng, crypto.randomUUID()))) {
      toast({ title: `At most ${MAX_REFS} quotes in one message`, description: "Send or remove one first." });
      return;
    }
    toast({ title: "Quoted in your reply", description: chipLabel(picked) });
    picked = null;
    pickedPng = undefined;
  }

  // ---- Annotate a screenshot ----
  let shot = $state<string | null>(null);
  async function startAnnotate() {
    if (phase !== "page" || annotating) return;
    cancelPick();
    try {
      shot = await browser.capture(LABEL, null, 1600);
      annotating = true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not take a picture of the page", description: errText(e) });
    }
  }
  function addAnnotation(png: string, text: string) {
    annotating = false;
    shot = null;
    if (!composerRefs.add(annotationRef(url, title ?? "", text, png, crypto.randomUUID()))) {
      toast({ title: `At most ${MAX_REFS} quotes in one message`, description: "Send or remove one first." });
      return;
    }
    toast({ title: "Added to your message", description: "The annotated picture goes with your next message." });
  }
  function closeAnnotate() {
    annotating = false;
    shot = null;
  }

  function viewKey(e: KeyboardEvent) {
    const ctrl = e.ctrlKey || e.metaKey;
    const inField = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
    if (!ctrl && !e.altKey && !inField && !annotating && (e.key === "p" || e.key === "P")) {
      e.preventDefault();
      if (picking) cancelPick();
      else startPick();
      return;
    }
    if (!ctrl && !e.altKey && !inField && !annotating && (e.key === "a" || e.key === "A")) {
      e.preventDefault();
      startAnnotate();
      return;
    }
    if (e.key === "Escape" && picking) {
      e.preventDefault();
      cancelPick();
      return;
    }
    if (ctrl && (e.key === "l" || e.key === "L")) {
      e.preventDefault();
      address?.focus();
      address?.select();
    } else if (e.key === "F5" || (ctrl && (e.key === "r" || e.key === "R"))) {
      e.preventDefault();
      act("reload");
    } else if (e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      act(e.key === "ArrowLeft" ? "back" : "forward");
    }
  }

  onMount(() => {
    let off: (() => void) | null = null;
    let stopped = false;
    browser.onNav(onNav).then((u) => (stopped ? u() : (off = u)), () => {});
    const ro = new ResizeObserver(() => {
      if (stage) {
        stageW = stage.clientWidth;
        stageH = stage.clientHeight;
      }
      syncBounds();
    });
    if (stage) ro.observe(stage);
    if (frame) ro.observe(frame);
    const onResize = () => syncBounds();
    window.addEventListener("resize", onResize);
    // Hide the native pane while any splitter is dragged (it would paint over the drag).
    const down = (e: PointerEvent) => {
      if ((e.target as Element | null)?.closest?.('[role="separator"]')) dragging = true;
    };
    const up = () => {
      if (dragging) {
        dragging = false;
        syncBounds();
      }
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
    // A reload of the app page does not unmount components: close the native pane so it is not left behind.
    const gone = () => {
      if (opened) browser.close(LABEL).catch(() => {});
    };
    window.addEventListener("pagehide", gone);
    browserAgent.listen();
    start();
    return () => {
      stopped = true;
      off?.();
      clearTimeout(pollTimer);
      // The pane goes away with this view: Claude's access to it ends too.
      if (chatId && browserAgent.isOn(chatId)) browserAgent.set(chatId, LABEL, false).catch(() => {});
      ro.disconnect();
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", up, true);
      window.removeEventListener("pagehide", gone);
      if (opened) browser.close(LABEL).catch(() => {});
    };
  });

  // The frame element is recreated when the stage content changes: observe the new one.
  $effect(() => {
    if (frame && opened) syncBounds();
  });

  // Show or hide the native pane. Runs after the shell's own overlay effect, so this view has the last word.
  let shown: boolean | null = null;
  $effect(() => {
    const v = paneVisible;
    void overlay.open;
    void app.paletteOpen;
    if (!opened) return;
    if (v) syncBounds();
    if (v === shown && !overlay.open && !app.paletteOpen) return;
    shown = v;
    browser.show(LABEL, v).catch(() => {});
  });

  // Requests from other views (a localhost link in the terminal).
  $effect(() => {
    const req = browserRequests.pending;
    if (!req || !mine(req) || !untrack(() => opened)) return;
    untrack(() => navigate(req.url));
  });

  const titleText = $derived(
    phase === "page" ? (title ?? (loading ? "Loading" : hostOf(url))) : phase === "error" ? "Page did not load" : phase === "fatal" ? "Browser unavailable" : "Start page",
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="browser {placement}" aria-label="Preview" data-testid="preview-pane" onkeydown={viewKey}>
  <div class="toolbar" data-testid="browser-toolbar" role="toolbar" aria-label="Browser controls">
    <div class="nav">
      <IconButton label="Back" keys="Alt+Left" size="sm" disabled={!canBack && !(phase !== "page" && hist.index >= 0)} onclick={() => act("back")}><ArrowLeft size={15} /></IconButton>
      <IconButton label="Forward" keys="Alt+Right" size="sm" disabled={!canForward || phase !== "page"} onclick={() => act("forward")}><ArrowRight size={15} /></IconButton>
      {#if loading}
        <IconButton label="Stop" keys="Esc" size="sm" onclick={() => act("stop")}><X size={15} /></IconButton>
      {:else}
        <IconButton label="Reload" keys="F5" size="sm" disabled={phase !== "page" && phase !== "error"} onclick={() => act("reload")}><RotateCw size={14} /></IconButton>
      {/if}
      <IconButton label="Start page" size="sm" active={phase === "start"} disabled={phase === "fatal" || phase === "starting"} onclick={home}><House size={14} /></IconButton>
    </div>

    <form class="address" class:editing role="search" onsubmit={(e) => { e.preventDefault(); go(input); }}>
      <span class="sec" data-sec={phase === "page" ? sec : "none"} title={sec === "secure" ? "Secure connection" : sec === "local" ? "Local server on this computer" : sec === "insecure" ? "Not secure" : ""}>
        {#if phase === "page" && sec === "secure"}<Lock size={13} aria-hidden="true" />
        {:else if phase === "page" && sec === "insecure"}<LockOpen size={13} aria-hidden="true" />
        {:else if phase === "page" && sec === "local"}<Server size={13} aria-hidden="true" />
        {:else}<Globe size={13} aria-hidden="true" />{/if}
      </span>
      <input
        bind:this={address}
        bind:value={input}
        data-testid="browser-address"
        aria-label="Address"
        placeholder="Type an address or search"
        spellcheck="false"
        autocomplete="off"
        disabled={phase === "fatal" || phase === "starting"}
        onfocus={() => {
          editing = true;
          if (url) input = url;
          queueMicrotask(() => address?.select());
        }}
        onblur={() => {
          editing = false;
          input = url ? displayUrl(url) : "";
        }}
        onkeydown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            input = url;
            address?.blur();
          }
        }}
      />
      {#if !editing}<span class="hint"><Kbd keys="Ctrl+L" size="sm" /></span>{/if}
    </form>

    <div class="presets" role="group" aria-label="Page width">
      {#each PRESETS as p (p.id)}
        <button type="button" class:on={preset === p.id} aria-pressed={preset === p.id} title={p.id === "fill" ? "Fill the space" : `${p.id} pixels wide`} onclick={() => (preset = p.id)}>{p.label}</button>
      {/each}
    </div>
    <div class="quote-tools">
      <IconButton label={picking ? "Stop picking" : "Pick an element to quote"} keys="P" size="sm" active={picking} disabled={phase !== "page" || annotating} onclick={() => (picking ? cancelPick() : startPick())} data-testid="browser-pick"><MousePointerClick size={14} /></IconButton>
      <IconButton label="Annotate a screenshot" keys="A" size="sm" active={annotating} disabled={phase !== "page" || annotating} onclick={startAnnotate} data-testid="browser-annotate"><Highlighter size={14} /></IconButton>
    </div>
    <IconButton label="Open in system browser" size="sm" disabled={!url} onclick={() => url && system.openExternal(url).catch(() => {})}><ExternalLink size={14} /></IconButton>
    {#if chatId}
      <button
        type="button"
        role="switch"
        class="claude"
        class:on={agentOn}
        aria-checked={agentOn}
        aria-label="Let Claude use this browser"
        title={agentOn ? "Claude can use this browser in this chat. Click to turn it off." : "Let Claude use this browser (from your next message in this chat)"}
        data-testid="browser-claude-switch"
        onclick={toggleAgent}
      >
        <Bot size={14} aria-hidden="true" /><span class="cl">Claude</span><span class="track" aria-hidden="true"><span class="thumb"></span></span>
      </button>
    {/if}
    {#if loading}<div class="loadbar" aria-hidden="true"></div>{/if}
  </div>

  {#each asks as a (a.id)}
    <div class="ask" role="alertdialog" aria-labelledby="ask-{a.id}" aria-describedby="ask-url-{a.id}" data-testid="browser-origin-ask">
      <ShieldQuestion size={16} aria-hidden="true" />
      <p><strong id="ask-{a.id}">Claude wants to open {a.site}</strong><span class="mono" id="ask-url-{a.id}">{a.url}</span></p>
      <div class="btns">
        <Button size="sm" onclick={() => browserAgent.answer(a.id, "once")}>Allow once</Button>
        <Button size="sm" variant="primary" onclick={() => browserAgent.answer(a.id, "chat")}>Allow for this chat</Button>
        <Button size="sm" variant="ghost" onclick={() => browserAgent.answer(a.id, "deny")}>Deny</Button>
      </div>
    </div>
  {/each}
  {#if using && lastUse}
    <div class="agentbar" role="status" data-testid="browser-agent-banner">
      <span class="pulse" aria-hidden="true"></span>
      <span class="what"><strong>Claude is using this browser</strong> · {toolWords(lastUse.tool)}</span>
      <Button size="sm" onclick={stopAgent} data-testid="browser-agent-stop">Stop</Button>
    </div>
  {/if}
  {#if picking}
    <div class="pickbar" role="status">
      <MousePointerClick size={14} aria-hidden="true" />
      <span>Click an element in the page to quote it. Esc cancels.</span>
      <Button size="sm" variant="ghost" onclick={cancelPick}>Cancel</Button>
    </div>
  {/if}
  {#if picked}
    <div class="picked" data-testid="browser-selection">
      {#if pickedPng}<img src="data:image/png;base64,{pickedPng}" alt="The picked element" />{/if}
      <div class="pmeta">
        <span class="sel mono" title={picked.selector}>{picked.selector}</span>
        <span class="pinfo">{picked.tag}{picked.name ? ` "${picked.name}"` : ""} · {picked.rect.width}×{picked.rect.height} · {pageName(picked.title, picked.url)}</span>
      </div>
      <div class="btns">
        <Button size="sm" variant="primary" onclick={quote} data-testid="browser-quote">Quote in reply</Button>
        <Button size="sm" variant="ghost" onclick={() => { picked = null; pickedPng = undefined; }}>Discard</Button>
      </div>
    </div>
  {/if}

  {#if servers.length && phase !== "fatal"}
    <div class="servers" role="status">
      {#each servers.slice(0, 2) as s (s.url)}
        <button type="button" class="server" data-testid="dev-server-suggestion" onclick={() => navigate(s.url)} title="Open {s.url}">
          <Zap size={12} aria-hidden="true" /><span class="mono">{hostOf(s.url)}</span> is up<span class="open">Open</span>
        </button>
      {/each}
    </div>
  {/if}
  <div class="framebar">
    <span class="title" data-testid="browser-title" title={titleText}>{titleText}</span>
    {#if phase === "page"}<span class="size mono" aria-label="Page size">{width} × {Math.max(0, stageH)}</span>{/if}
  </div>

  <div class="stage" bind:this={stage} data-testid="browser-viewport">
    <div class="frame" class:framed={preset !== "fill"} bind:this={frame} style:width="{width}px">
      {#if phase === "start"}
        <div class="startpage">
          <h2>Open a page</h2>
          <p>Type an address above, or pick one of these. Local servers open over http, everything else is searched.</p>
          {#if homeUrl}
            <div class="group">
              <h3>{isLocal(homeUrl) ? "Your dev server" : "Home page"}</h3>
              <button type="button" class="site" onclick={() => navigate(homeUrl)}>
                <span class="icon">{#if isLocal(homeUrl)}<Server size={14} />{:else}<House size={14} />{/if}</span>
                <span class="name">{hostOf(homeUrl)}</span>
                <span class="url mono">{displayUrl(homeUrl)}</span>
                <ChevronRight size={14} />
              </button>
            </div>
          {/if}
          {#if recent.length}
            <div class="group">
              <h3>Recent</h3>
              {#each recent.slice(0, 6) as s (s.url)}
                <button type="button" class="site" onclick={() => navigate(s.url)} title={s.url}>
                  <span class="icon"><History size={14} /></span>
                  <span class="name">{s.title}</span>
                  <span class="url mono">{displayUrl(s.url)}</span>
                  <ChevronRight size={14} />
                </button>
              {/each}
            </div>
          {:else if !homeUrl}
            <EmptyState compact title="No preview server" body="Start your dev server, then type its address above, for example localhost:5173." />
          {/if}
        </div>
      {:else if phase === "error"}
        {#if pageError === FRAME_REFUSED}
          <EmptyState compact title="This site cannot be shown here" body="It does not allow being shown inside another app. Open it in your system browser instead." data-testid="browser-page-error">
            {#snippet icon()}<ExternalLink size={28} strokeWidth={1.5} />{/snippet}
            {#snippet actions()}
              <Button variant="primary" onclick={() => system.openExternal(url).catch(() => {})}>Open in system browser</Button>
              <Button onclick={() => act("back")} disabled={hist.index < 0}>Go back</Button>
            {/snippet}
            <span class="mono">{displayUrl(url)}</span>
          </EmptyState>
        {:else}
          <EmptyState compact tone="error" title="This page did not load" body={pageError} data-testid="browser-page-error">
            {#snippet actions()}
              <Button variant="primary" onclick={() => navigate(url)}>Try again</Button>
              <Button onclick={() => system.openExternal(url).catch(() => {})}>Open in system browser</Button>
            {/snippet}
            <span class="mono">{displayUrl(url)}</span>
          </EmptyState>
        {/if}
      {:else if phase === "fatal"}
        <EmptyState tone="error" title="The browser could not start" body={fatal} data-testid="browser-error">
          {#snippet actions()}
            <Button variant="primary" onclick={start}>Try again</Button>
          {/snippet}
          Pages can still open in your system browser.
        </EmptyState>
      {:else if phase === "page" && !paneVisible && opened}
        <div class="paused" aria-hidden="true"></div>
      {/if}
    </div>
    {#if annotating && shot}
      <Annotator png={shot} site={hostOf(url)} onadd={addAnnotation} oncancel={closeAnnotate} />
    {/if}
  </div>
</section>

<style>
  .servers { display: flex; flex-wrap: wrap; gap: var(--s-2); padding: var(--s-2) var(--s-3) 0; flex: none; }
  .server { display: inline-flex; align-items: center; gap: var(--s-2); height: 24px; padding: 0 var(--s-2); border: 1px solid oklch(from var(--success) l c h / 0.4); border-radius: var(--radius-sm); background: oklch(from var(--success) l c h / 0.08); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .server :global(svg) { color: var(--success); }
  .server:hover { background: oklch(from var(--success) l c h / 0.16); }
  .server .open { color: var(--text-2); text-decoration: underline; margin-left: var(--s-1); }
  @container preview (max-width: 600px) {
    .browser .presets, .browser .hint { display: none; }
    .browser .toolbar { gap: var(--s-2); padding: 0 var(--s-2); }
    .browser .address { min-width: 0; }
  }
  /* Quote tools, the Claude switch and the bars under the toolbar. */
  .quote-tools { display: flex; align-items: center; gap: var(--s-0); flex: none; }
  .claude {
    display: inline-flex; align-items: center; gap: var(--s-2); flex: none; height: calc(var(--control-height) - 4px); padding: 0 var(--s-2);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: transparent; color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer;
  }
  .claude:hover { border-color: var(--border-strong); color: var(--text-1); }
  .claude:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .claude.on { border-color: oklch(from var(--accent) l c h / 0.5); background: var(--accent-wash); color: var(--text-1); }
  .claude .track { position: relative; width: 24px; height: 14px; border-radius: 7px; background: var(--bg-4); transition: background var(--dur-fast) var(--ease-out); }
  .claude .thumb { position: absolute; top: 2px; left: 2px; width: 10px; height: 10px; border-radius: 50%; background: var(--text-2); transition: transform var(--dur-fast) var(--ease-out); }
  .claude.on .track { background: var(--accent); }
  .claude.on .thumb { transform: translateX(10px); background: var(--accent-ink); }
  .ask, .agentbar, .pickbar, .picked {
    display: flex; align-items: center; gap: var(--s-3); flex: none; min-width: 0;
    padding: var(--s-2) var(--s-3); border-bottom: 1px solid var(--border-subtle); font-size: var(--fs-13); color: var(--text-1);
  }
  .ask { flex-wrap: wrap; background: oklch(from var(--warn) l c h / 0.10); }
  .ask > :global(svg) { color: var(--warn); flex: none; }
  .ask p { display: flex; flex-direction: column; gap: 1px; margin: 0; flex: 1; min-width: 160px; }
  .ask p .mono { color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .btns { display: flex; flex-wrap: wrap; gap: var(--s-2); flex: none; }
  .agentbar { background: var(--accent-wash); }
  .agentbar .what { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .agentbar .what strong { color: var(--text-1); font-weight: var(--w-strong); }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: var(--accent); flex: none; animation: pulse 1.4s var(--ease-in-out) infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  :global([data-motion="reduce"]) .pulse { animation: none; }
  @media (prefers-reduced-motion: reduce) { .pulse { animation: none; } }
  .pickbar { background: var(--bg-2); color: var(--text-2); }
  .pickbar > span { flex: 1; min-width: 0; }
  .pickbar > :global(svg) { color: var(--accent); flex: none; }
  .picked { flex-wrap: wrap; background: var(--bg-2); }
  .picked img { width: 72px; height: 44px; object-fit: contain; object-position: left center; border-radius: var(--radius-xs); background: var(--bg-0); border: 1px solid var(--border-subtle); flex: none; }
  .pmeta { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 140px; }
  .pmeta .sel { color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pmeta .pinfo { color: var(--text-3); font-size: var(--fs-12); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @container preview (max-width: 600px) {
    .browser .claude .cl { display: none; }
  }
  @container preview (max-width: 420px) {
    .browser .size { display: none; }
    .browser .nav :global(button[aria-label="Start page"]) { display: none; }
  }
  .browser { container: preview / inline-size; position: relative; display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; background: var(--bg-1); }
  .toolbar {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    height: calc(var(--tabstrip-height) + 6px);
    padding: 0 var(--s-3);
    border-bottom: 1px solid var(--border-subtle);
    flex: none;
    min-width: 0;
  }
  .nav { display: flex; align-items: center; gap: var(--s-0); flex: none; }
  .address {
    flex: 1;
    min-width: 120px;
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: var(--control-height);
    padding: 0 var(--s-2) 0 var(--s-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-0);
    transition: border-color var(--dur-instant) var(--ease-out);
  }
  .address:hover { border-color: var(--border-strong); }
  .address.editing { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .address input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text-1);
    font-family: var(--font-mono);
    font-size: var(--fs-12);
  }
  .address input::placeholder { color: var(--text-3); font-family: var(--font-ui); font-size: var(--fs-13); }
  .address input:focus-visible { box-shadow: none; }
  .sec { display: inline-flex; color: var(--text-3); flex: none; }
  .sec[data-sec="secure"] { color: var(--success); }
  .sec[data-sec="insecure"] { color: var(--warn); }
  .sec[data-sec="local"] { color: var(--info); }
  .hint { display: inline-flex; }
  .presets { display: flex; gap: var(--s-0); padding: var(--s-0); border-radius: var(--radius-sm); background: var(--bg-2); flex: none; }
  .presets button {
    height: calc(var(--control-height) - 6px);
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-3);
    font-family: var(--font-mono);
    font-size: var(--fs-11);
    cursor: pointer;
  }
  .presets button:first-child { font-family: var(--font-ui); font-size: var(--fs-12); }
  .presets button:hover { color: var(--text-1); }
  .presets button.on { background: var(--bg-4); color: var(--text-1); }
  .loadbar { position: absolute; left: 0; right: 0; bottom: -1px; height: 2px; overflow: hidden; }
  .loadbar::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 30%;
    background: var(--accent);
    animation: slide 1s var(--ease-in-out) infinite;
  }
  @keyframes slide { from { left: -30%; } to { left: 100%; } }
  :global([data-motion="reduce"]) .loadbar::after { animation: none; left: 0; width: 100%; opacity: 0.6; }
  @media (prefers-reduced-motion: reduce) { .loadbar::after { animation: none; left: 0; width: 100%; opacity: 0.6; } }

  .framebar { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); height: 24px; padding: 0 var(--s-4); flex: none; color: var(--text-3); font-size: var(--fs-12); background: var(--bg-1); }
  .title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); }
  .size { flex: none; color: var(--text-3); }

  .stage { position: relative; flex: 1; min-height: 0; display: flex; justify-content: center; background: var(--bg-0); border-top: 1px solid var(--border-subtle); overflow: hidden; }
  .frame { position: relative; height: 100%; display: flex; flex-direction: column; overflow: auto; background: var(--bg-1); }
  .frame.framed { border-left: 1px solid var(--border-strong); border-right: 1px solid var(--border-strong); }
  .paused { flex: 1; background: var(--bg-2); }

  .startpage { width: 100%; max-width: 560px; margin: 0 auto; padding: var(--s-9) var(--s-6) var(--s-6); }
  .startpage h2 { margin: 0; font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); color: var(--text-1); }
  .startpage > p { margin: var(--s-2) 0 var(--s-7); color: var(--text-2); line-height: var(--lh-prose); text-wrap: pretty; }
  .group { margin-bottom: var(--s-6); }
  .group h3 { margin: 0 0 var(--s-2); font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-3); }
  .site {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) minmax(0, auto) auto;
    align-items: center;
    gap: var(--s-3);
    width: 100%;
    min-height: 36px;
    padding: 0 var(--s-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-3);
    text-align: left;
    cursor: pointer;
  }
  .site:hover { background: var(--bg-3); color: var(--text-2); }
  .site .icon { display: inline-flex; color: var(--text-3); }
  .site .name { color: var(--text-1); font-weight: var(--w-medium); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .site .url { color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
