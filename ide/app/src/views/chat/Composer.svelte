<!-- The composer: autosize input, slash menu, @ mentions (files, skills, agents, memory), image paste and drop,
     pickers, send. While the agent works, Enter queues (chips above: drag to reorder, click to edit, x to remove)
     and Ctrl+Enter steers (interrupts and delivers now). Shift+Enter adds a line, Esc stops a running reply.
     The Long-horizon chip (on by default) switches the mode to Auto when turned on (one way: picking Auto by hand
     never turns it on, and Plan or Ask first can still be picked after). While the chat's job works, Enter asks a
     read only side question and Ctrl+Enter sends a course correction to the job (lh.logic.ts sendRoute). -->
<script lang="ts">
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import Square from "@lucide/svelte/icons/square";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import X from "@lucide/svelte/icons/x";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import Moon from "@lucide/svelte/icons/moon";
  import Navigation from "@lucide/svelte/icons/navigation";
  import { composerHint, LH_LINE, pickMode as pickModeLogic, sendRoute } from "./lh.logic";
  import { toast } from "../../lib/ui";
  import { mentionAt, rankPaths, sessionResources } from "./chat.logic";
  // The / menu (owner's skills, commands and agents, ranked, with descriptions) in its own component.
  import SlashMenu from "./SlashMenu.svelte";
  import { slashAction, slashMenu, slashTag, type SlashItem } from "./slash.logic";
  import { slashLib } from "./slash.svelte";
  import { chats, type Attachment, type ChatTab } from "./chat.svelte";
  import MicButton from "./MicButton.svelte";
  import Preview from "../../lib/voice/Preview.svelte";
  import { voice } from "../../lib/voice/voice.svelte";
  // Quotes from the browser pane (picked elements, annotated screenshots) wait here as chips.
  import ComposerChips from "../browser/ComposerChips.svelte";
  // On demand context (Tools popover, skill chips).
  import ToolsPopover from "./ToolsPopover.svelte";
  import SkillChips from "./vitals/SkillChips.svelte";
  import { ondemand } from "./vitals/ondemand.svelte";
  import { composerRefs } from "../../lib/state/composerRefs.svelte";
  import { refImages, withRefs } from "../../lib/state/composerRefs.logic";

  /** The mode control: the CLI permission modes in plain words. */
  const MODES = [
    { value: "default", label: "Ask first", hint: "Asks before edits and commands" },
    { value: "plan", label: "Plan", hint: "Reads and plans, changes nothing" },
    { value: "auto", label: "Auto", hint: "Decides for itself what is safe" },
  ];

  let { tab, disabledReason = null }: { tab: ChatTab | null; disabledReason?: string | null } = $props();

  let ta = $state<HTMLTextAreaElement | null>(null);
  let fileInput = $state<HTMLInputElement | null>(null);
  let caret = $state(0);
  let menuIndex = $state(0);
  let menuClosed = $state(false);
  let dragging = $state(false);
  let local = $state("");

  const text = $derived(tab ? tab.draft : local);
  const running = $derived(!!tab?.state.running);
  const disabled = $derived(!!disabledReason || !tab);
  const lh = $derived(!!tab?.longHorizon);
  const jobLive = $derived(!!tab?.jobLive);
  const hint = $derived(tab ? composerHint({ longHorizon: lh, jobLive, empty: tab.empty, permission: tab.permission }) : null);
  const placeholder = $derived(
    disabledReason ?? (jobLive ? "Ask a side question (read only). Ctrl+Enter steers the job."
      : running ? "Reply while Claude works. Your message waits its turn."
      : lh && tab?.permission === "plan" ? "Say what you want done. Claude plans first."
      : "Ask Claude about this project. / for commands, @ for files"),
  );

  function pickMode(value: string) {
    if (!tab || jobLive) return;
    // Only the mode changes: Long-horizon stays as it is (Auto by hand never turns it on).
    tab.permission = pickModeLogic(lh, value).permission;
  }

  const slash = $derived(slashMenu(text, slashLib.items));
  const mention = $derived(slash ? null : mentionAt(text, caret));
  /** Built in Claude Code agent types, plus any this chat used. */
  const BUILTIN_AGENTS = ["general-purpose", "Explore", "Plan"];
  const mentionPool = $derived.by(() => {
    const res = tab ? sessionResources(tab.state.items) : { skills: [], agents: [], memory: [] };
    const files = chats.files ?? [];
    const memory = [...new Set([...res.memory, ...files.filter((f) => /(^|\/)(CLAUDE|AGENTS)\.md$/i.test(f))])];
    return [
      ...memory.map((v) => ({ v, kind: "memory" })),
      ...[...new Set([...res.skills, ...chats.library.filter((l) => l.kind === "skill").map((l) => l.name)])].map((v) => ({ v, kind: "skill" })),
      ...[...new Set([...res.agents, ...chats.library.filter((l) => l.kind === "agent").map((l) => l.name), ...BUILTIN_AGENTS])].map((v) => ({ v, kind: "agent" })),
      ...files.filter((f) => !memory.includes(f)).map((v) => ({ v, kind: "file" })),
    ];
  });
  const mentionHits = $derived.by(() => {
    if (!mention) return [];
    const byValue = new Map(mentionPool.map((x) => [x.v, x.kind]));
    return rankPaths(mentionPool.map((x) => x.v), mention.query, 9).map((v) => ({ v, kind: byValue.get(v) ?? "file" }));
  });
  type Entry = { id: string; label: string; hint: string; tag?: string; apply: () => void };
  const entries = $derived.by((): Entry[] => {
    if (menuClosed) return [];
    if (slash) return slash.map((c: SlashItem) => ({ id: `${c.kind}:${c.insert}`, label: `/${c.insert}`, hint: c.hint, tag: slashTag(c), apply: () => pickSlash(c) }));
    if (mention) return mentionHits.map((p) => ({ id: p.v, label: p.v, hint: p.kind, apply: () => pickMention(p.v) }));
    return [];
  });

  $effect(() => {
    if (mention && tab) void chats.loadFiles(tab.cwd);
  });
  $effect(() => {
    void entries.length;
    menuIndex = 0;
  });

  function setText(v: string) {
    if (tab) tab.draft = v;
    else local = v;
    autosize();
  }

  let saveTimer = 0;
  function oninput() {
    menuClosed = false;
    caret = ta?.selectionStart ?? 0;
    autosize();
    if (tab) {
      clearTimeout(saveTimer);
      const t = tab;
      saveTimer = window.setTimeout(() => chats.saveDraft(t), 400);
    }
  }

  function autosize() {
    const el = ta;
    if (!el) return;
    requestAnimationFrame(() => {
      el.style.height = "auto";
      el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
    });
  }
  $effect(() => {
    void tab?.key;
    autosize();
  });

  $effect(() => {
    if (tab) void chats.loadLibrary(tab.cwd);
  });

  function pickSlash(c: SlashItem) {
    // slash.logic.ts slashAction: a skill becomes a chip (its SKILL.md goes in with the next message) unless the chat
    // loads everything, where `/name` goes to Claude Code as typed; Longhaul commands without an argument run now.
    const act = slashAction(c, tab?.startup ?? "smart");
    if (act.kind === "chip" && tab) {
      ondemand.addChip(tab.key, act.skill);
      setText("");
    } else if (act.kind === "command") {
      setText("");
      if (tab) chats.command(act.text, tab);
    } else setText(act.kind === "text" ? act.text : "");
    ta?.focus();
  }

  function pickMention(p: string) {
    if (!mention) return;
    const before = text.slice(0, mention.start);
    const after = text.slice(caret);
    const insert = `@${p} `;
    setText(before + insert + after);
    const pos = before.length + insert.length;
    requestAnimationFrame(() => {
      ta?.setSelectionRange(pos, pos);
      caret = pos;
    });
    ta?.focus();
  }

  function send(steer = false) {
    if (!tab || disabled) return;
    // Browser quotes become text before the message; their pictures go with the images.
    const refs = composerRefs.items;
    const body = withRefs(text.trim(), refs);
    const images = refs.length ? [...tab.attachments, ...refImages(refs)] : tab.attachments;
    if (!body && !images.length) return;
    if (!refs.length && chats.command(body, tab)) {
      setText("");
      return;
    }
    const route = sendRoute({ longHorizon: tab.longHorizon, jobLive: tab.jobLive, ctrl: steer, running, permission: tab.permission });
    if (route.kind === "steer") {
      if (tab.attachments.length) toast({ title: "Images stay here", description: "A course correction is words only. The images are still attached." });
      void tab.steerJob(body);
      composerRefs.clear();
      setText("");
      chats.saveDraft(tab);
      return;
    }
    if (route.kind === "chat" && route.interrupt) void tab.steer(body, images);
    else tab.submit(body, images);
    composerRefs.clear();
    tab.attachments = [];
    setText("");
    chats.saveDraft(tab);
  }

  function onkeydown(e: KeyboardEvent) {
    if (entries.length) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        menuIndex = (menuIndex + (e.key === "ArrowDown" ? 1 : entries.length - 1)) % entries.length;
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        entries[menuIndex]?.apply();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        menuClosed = true;
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send(e.ctrlKey || e.metaKey);
    } else if (e.key === "Escape" && running) {
      e.preventDefault();
      void tab?.interrupt();
    }
  }

  async function addFiles(files: FileList | File[]) {
    if (!tab) return;
    const t = tab;
    const imgs = [...files].filter((f) => f.type.startsWith("image/"));
    if (!imgs.length) {
      toast({ title: "Only images can be attached", description: "Mention files with @ instead." });
      return;
    }
    for (const f of imgs) {
      if (f.size > 5 * 1024 * 1024) {
        toast({ kind: "danger", title: `${f.name || "Image"} is too large`, description: "Images up to 5 MB can be attached." });
        continue;
      }
      const data = await new Promise<string>((res, rej) => {
        const r = new FileReader();
        r.onload = () => res(String(r.result).split(",")[1] ?? "");
        r.onerror = () => rej(r.error);
        r.readAsDataURL(f);
      });
      const a: Attachment = { id: crypto.randomUUID(), name: f.name || "Pasted image", media_type: f.type, data, url: URL.createObjectURL(f) };
      t.attachments = [...t.attachments, a];
    }
  }

  function onpaste(e: ClipboardEvent) {
    const files = e.clipboardData?.files;
    if (files && files.length) {
      e.preventDefault();
      void addFiles(files);
    }
  }
  function ondrop(e: DragEvent) {
    dragging = false;
    if (e.dataTransfer?.files.length) {
      e.preventDefault();
      void addFiles(e.dataTransfer.files);
    }
  }
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);
  function editQueued(i: number) {
    if (!tab) return;
    const q = tab.unqueue(i);
    if (!q) return;
    setText(text ? `${q.text}\n${text}` : q.text);
    tab.attachments = [...q.images, ...tab.attachments];
    ta?.focus();
  }

  // Dictation: spoken words go in at the caret; nothing is sent unless the person chose that.
  let taScroll = $state(0);
  $effect(() =>
    voice.attach({
      text: () => text,
      selection: () => [ta?.selectionStart ?? text.length, ta?.selectionEnd ?? text.length],
      replace: (next, pos) => {
        setText(next);
        caret = pos;
        if (tab) chats.saveDraft(tab);
        requestAnimationFrame(() => ta?.setSelectionRange(pos, pos));
      },
      send: () => send(false),
    }),
  );

  function removeAttachment(a: Attachment) {
    if (!tab) return;
    URL.revokeObjectURL(a.url);
    tab.attachments = tab.attachments.filter((x) => x.id !== a.id);
  }
</script>

<div class="composer-wrap">
  {#if tab && tab.queue.length}
    <ul class="queue" aria-label="Queued messages" data-testid="queue">
      {#each tab.queue as q, i (i)}
        <li
          class="queued"
          class:steer={q.steer}
          class:over={dragOver === i}
          draggable="true"
          ondragstart={(e) => { dragFrom = i; e.dataTransfer?.setData("text/plain", String(i)); }}
          ondragover={(e) => { if (dragFrom !== null) { e.preventDefault(); dragOver = i; } }}
          ondragleave={() => (dragOver = null)}
          ondrop={(e) => { e.preventDefault(); e.stopPropagation(); if (dragFrom !== null && tab) tab.moveQueued(dragFrom, i); dragFrom = null; dragOver = null; }}
          ondragend={() => { dragFrom = null; dragOver = null; }}
          data-testid="queued-message"
        >
          <GripVertical size={12} class="grip" aria-hidden="true" />
          <span class="ql">{q.steer ? "Steer next" : `Queued ${i + 1}`}</span>
          <button type="button" class="qt" title="Edit: {q.text}" onclick={() => editQueued(i)}>{q.text}</button>
          {#if i > 0}<button type="button" class="qx" aria-label="Move up" title="Move up" onclick={() => tab?.moveQueued(i, i - 1)}>↑</button>{/if}
          <button type="button" class="qx" aria-label="Remove queued message" title="Remove" onclick={() => tab?.unqueue(i)}><X size={12} /></button>
        </li>
      {/each}
    </ul>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="composer"
    class:dragging
    class:disabled
    data-testid="composer"
    ondragover={(e) => { if (e.dataTransfer?.types.includes("Files")) { e.preventDefault(); dragging = true; } }}
    ondragleave={() => (dragging = false)}
    {ondrop}
  >
    {#if !menuClosed && (slash || mention)}
      <SlashMenu
        {entries}
        index={menuIndex}
        kind={slash ? "slash" : "mention"}
        loading={!!slash && slashLib.loading}
        empty={slash ? `Nothing called "${text.slice(1)}". Skills, commands and agents show here.` : mention && chats.files && !mentionHits.length ? `No files match "${mention.query}"` : null}
        onpick={(i) => entries[i]?.apply()}
        onhover={(i) => (menuIndex = i)}
      />
    {/if}
    {#if tab && tab.attachments.length}
      <div class="chips">
        {#each tab.attachments as a (a.id)}
          <span class="chip">
            <img src={a.url} alt="" />
            <span class="cn" title={a.name}>{a.name}</span>
            <button type="button" aria-label="Remove {a.name}" onclick={() => removeAttachment(a)}><X size={12} /></button>
          </span>
        {/each}
      </div>
    {/if}
    {#if tab && composerRefs.items.length}<ComposerChips />{/if}
    {#if tab}<SkillChips chatKey={tab.key} />{/if}
    <div class="ta-wrap" class:dictating={!!voice.interim}>
    {#if voice.interim}<Preview {text} caret={ta?.selectionStart ?? text.length} interim={voice.interim} scroll={taScroll} />{/if}
    <textarea
      bind:this={ta}
      onscroll={() => (taScroll = ta?.scrollTop ?? 0)}
      value={text}
      oninput={(e) => { setText((e.currentTarget as HTMLTextAreaElement).value); oninput(); }}
      onkeyup={() => (caret = ta?.selectionStart ?? 0)}
      onclick={() => (caret = ta?.selectionStart ?? 0)}
      {onkeydown}
      {onpaste}
      rows={1}
      {placeholder}
      aria-label="Message"
      aria-controls={entries.length ? "composer-menu" : undefined}
      aria-activedescendant={entries.length ? `composer-opt-${menuIndex}` : undefined}
      aria-autocomplete="list"
      data-testid="composer-input"
      disabled={disabled}
    ></textarea>
    </div>
    <div class="bar">
      <button type="button" class="icon" aria-label="Attach an image" title="Attach an image" disabled={disabled} onclick={() => fileInput?.click()}>
        <Paperclip size={15} />
      </button>
      <input bind:this={fileInput} type="file" accept="image/*" multiple hidden onchange={(e) => { const f = (e.currentTarget as HTMLInputElement).files; if (f) void addFiles(f); }} />
      {#if tab}
        {@const t = tab}
        <button
          type="button"
          role="switch"
          class="lh"
          class:on={lh}
          aria-checked={lh}
          data-testid="lh-toggle"
          disabled={disabled || jobLive}
          title={jobLive ? `${LH_LINE} This chat's job is working, so it stays on until the job finishes.` : lh ? `${LH_LINE} It works on Auto when turned on. Click to turn it off for this chat; the mode stays.` : `${LH_LINE} Turning it on switches the mode to Auto.`}
          onclick={() => t.setLongHorizon(!lh)}
        ><Moon size={12} aria-hidden="true" />Long-horizon<span class="st">{lh ? "On" : "Off"}</span></button>
        <div class="modes" class:forced={jobLive} role="radiogroup" aria-label="Mode" data-testid="composer-permission">
          {#each MODES as m (m.value)}
            {@const on = t.effectivePermission === m.value}
            <button type="button" role="radio" aria-checked={on} class:on title={jobLive ? "The job is the only writer until it finishes" : m.hint} disabled={disabled || jobLive} data-mode={m.value} onclick={() => pickMode(m.value)}>{m.label}</button>
          {/each}
        </div>
      {:else}
        <div class="modes" role="radiogroup" aria-label="Mode" data-testid="composer-permission">
          {#each MODES as m (m.value)}<button type="button" role="radio" aria-checked={m.value === "default"} class:on={m.value === "default"} disabled>{m.label}</button>{/each}
        </div>
      {/if}
      <span class="grow"></span>
      <ToolsPopover {tab} {disabled} />
      <MicButton {disabled} />
      {#if !running && !jobLive}<span class="keys" aria-hidden="true">Enter to send</span>{/if}
      {#if running}
        <button type="button" class="send stop" aria-label="Stop the reply" title="Stop (Esc)" data-testid="composer-stop" onclick={() => tab?.interrupt()}>
          <Square size={12} fill="currentColor" />
        </button>
      {/if}
      {#if jobLive}
        <div class="split" role="group" aria-label="Ask or steer the job">
          <button type="button" class="half" data-testid="composer-send" title="A side question to this chat's Claude. It only reads." disabled={disabled || !text.trim()} onclick={() => send(false)}>
            {running ? "Queue" : "Ask"} <span class="k">Enter</span>
          </button>
          <button type="button" class="half steer" data-testid="composer-steer-job" title="A course correction for the job" disabled={disabled || !text.trim() || tab?.lhBusy === "steer"} onclick={() => send(true)}>
            <Navigation size={11} aria-hidden="true" />Steer job <span class="k">Ctrl+Enter</span>
          </button>
        </div>
      {:else if running}
        <div class="split" role="group" aria-label="Send while Claude works">
          <button type="button" class="half" data-testid="composer-send" title="Queue: sent when this turn ends" disabled={disabled || !text.trim()} onclick={() => send(false)}>
            Queue <span class="k">Enter</span>
          </button>
          <button type="button" class="half steer" data-testid="composer-steer" title="Steer: interrupt and deliver now" disabled={disabled || !text.trim()} onclick={() => send(true)}>
            Steer <span class="k">Ctrl+Enter</span>
          </button>
        </div>
      {:else}
        <button
          type="button"
          class="send"
          aria-label="Send message"
          title="Send (Enter)"
          data-testid="composer-send"
          disabled={disabled || (!text.trim() && !(tab?.attachments.length) && !composerRefs.items.length)}
          onclick={() => send(false)}
        >
          <ArrowUp size={15} strokeWidth={2.25} />
        </button>
      {/if}
    </div>
  </div>
  {#if hint}<p class="lh-hint" class:lock={jobLive} data-testid="lh-hint">{#if !jobLive}<Moon size={12} aria-hidden="true" />{/if}{hint}</p>{/if}
</div>

<style>
  .composer-wrap { max-width: 760px; width: 100%; margin: 0 auto; padding: 0 var(--s-6) var(--s-4); }
  .composer-wrap { container-type: inline-size; }
  @container (max-width: 600px) { .keys { display: none; } }
  @container (max-width: 430px) { .lh .st { display: none; } .modes button { padding: 0 var(--s-2); } }
  .composer {
    position: relative; display: flex; flex-direction: column; gap: var(--s-2);
    background: var(--bg-2); border: 1px solid var(--border-strong); border-radius: var(--radius-lg);
    padding: var(--s-3) var(--s-3) var(--s-2); box-shadow: var(--highlight-top);
    transition: border-color var(--dur-fast) var(--ease-out);
  }
  .composer:focus-within { border-color: var(--border-control); box-shadow: var(--highlight-top), 0 0 0 3px var(--accent-wash); }
  textarea:focus, textarea:focus-visible { outline: 0; box-shadow: none; }
  .composer.dragging { border-color: var(--accent); border-style: dashed; }
  textarea {
    resize: none; border: 0; outline: 0; background: transparent; color: var(--text-1); font: inherit; font-size: var(--fs-14);
    line-height: var(--lh-prose); padding: var(--s-1) var(--s-2); min-height: 26px; max-height: 240px; overflow-y: auto;
  }
  textarea::placeholder { color: var(--text-3); }
  .ta-wrap { position: relative; display: flex; flex-direction: column; min-width: 0; }
  .ta-wrap.dictating textarea { color: transparent; caret-color: transparent; }
  textarea:disabled { cursor: not-allowed; }
  .bar { display: flex; align-items: center; gap: var(--s-2); min-width: 0; flex-wrap: wrap; }
  .grow { flex: 1; }
  .keys { color: var(--text-3); font-size: var(--fs-11); font-family: var(--font-mono); white-space: nowrap; }
  .icon {
    display: inline-grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); cursor: pointer;
  }
  .icon:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .icon:disabled { color: var(--text-disabled); cursor: default; }
  .send {
    display: inline-grid; place-items: center; width: 30px; height: 30px; border-radius: 50%; border: 0; cursor: pointer;
    background: var(--accent); color: var(--accent-ink);
    transition: transform var(--dur-instant) var(--ease-out), background var(--dur-instant);
  }
  .send:active:not(:disabled) { transform: translateY(0.5px); }
  .send:disabled { background: var(--bg-4); color: var(--text-3); cursor: default; }
  .send.stop { background: var(--bg-4); color: var(--text-1); border: 1px solid var(--border-strong); }
  .send.stop:hover { background: var(--bg-3); }
  .icon:focus-visible, .send:focus-visible, .chip button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .chips { display: flex; flex-wrap: wrap; gap: var(--s-2); padding: 0 var(--s-1); }
  .chip {
    display: inline-flex; align-items: center; gap: var(--s-2); height: 32px; padding: 0 var(--s-1) 0 var(--s-1);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-1); max-width: 220px; font-size: var(--fs-12);
  }
  .chip img { width: 24px; height: 24px; object-fit: cover; border-radius: var(--radius-xs); }
  .cn { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .chip button { display: inline-grid; place-items: center; width: 20px; height: 20px; border: 0; background: none; color: var(--text-3); border-radius: var(--radius-xs); cursor: pointer; }
  .chip button:hover { color: var(--text-1); background: var(--bg-3); }
  .queue { list-style: none; margin: 0 0 var(--s-2); padding: 0; display: flex; flex-direction: column; gap: var(--s-1); }
  .queued {
    display: flex; gap: var(--s-2); align-items: center; height: 28px; padding: 0 var(--s-1) 0 var(--s-2); border-radius: var(--radius-sm); background: var(--bg-2);
    border: 1px dashed var(--border-strong); color: var(--text-2); font-size: var(--fs-12); min-width: 0; cursor: grab;
    animation: qin var(--dur-base) var(--ease-detent);
  }
  @keyframes qin { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
  .queued.over { border-color: var(--accent); }
  .queued.steer { border-style: solid; border-color: var(--accent); }
  .queued :global(.grip) { color: var(--text-3); flex: none; }
  .ql { color: var(--text-3); font-size: var(--fs-11); flex: none; }
  .qt { flex: 1; min-width: 0; text-align: left; background: none; border: 0; padding: 0; color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: text; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .qx { display: inline-grid; place-items: center; width: 22px; height: 22px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; font: inherit; }
  .qx:hover { color: var(--text-1); background: var(--bg-3); }
  .qt:focus-visible, .qx:focus-visible, .half:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .modes { display: inline-flex; height: calc(var(--control-height) - 4px); padding: 2px; gap: 2px; border-radius: var(--radius-sm); background: var(--bg-1); border: 1px solid var(--border-subtle); }
  .modes button { padding: 0 var(--s-3); border: 0; border-radius: 3px; background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .modes button:hover:not(:disabled) { color: var(--text-1); }
  .modes button.on { background: var(--bg-3); color: var(--text-1); box-shadow: var(--highlight-top); }
  .modes button.on[data-mode="plan"] { color: var(--info); }
  .modes button.on[data-mode="auto"] { color: color-mix(in oklch, var(--warn) 50%, var(--text-1)); }
  .modes button:disabled { color: var(--text-disabled); cursor: default; }
  .modes button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .modes.forced button.on[data-mode="plan"] { color: var(--info); }
  .modes.forced button:not(.on) { color: var(--text-3); }
  .lh {
    display: inline-flex; align-items: center; gap: var(--s-1); height: calc(var(--control-height) - 4px); padding: 0 var(--s-2) 0 var(--s-2);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-1); color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap;
  }
  .lh:hover:not(:disabled) { color: var(--text-1); border-color: var(--border-control); }
  .lh.on { color: var(--text-1); border-color: color-mix(in oklch, var(--accent) 55%, var(--border-subtle)); background: var(--accent-wash); }
  .lh.on :global(svg) { color: var(--accent); }
  .lh .st { margin-left: 2px; font-size: var(--fs-11); color: var(--text-3); font-variant-caps: all-small-caps; letter-spacing: 0.02em; }
  .lh.on .st { color: var(--text-2); }
  .lh:disabled { cursor: default; }
  .lh:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .lh-hint { display: flex; align-items: center; gap: var(--s-2); margin: var(--s-2) var(--s-2) 0; color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-ui); }
  .lh-hint :global(svg) { color: var(--accent); flex: none; }
  .lh-hint.lock { color: var(--text-2); }
  .split { display: inline-flex; height: 30px; border-radius: 15px; overflow: hidden; border: 1px solid var(--border-strong); }
  .half { display: inline-flex; align-items: center; gap: var(--s-2); padding: 0 var(--s-3); border: 0; background: var(--bg-3); color: var(--text-1); font: inherit; font-size: var(--fs-12); font-weight: var(--w-medium); cursor: pointer; }
  .half + .half { border-left: 1px solid var(--border-strong); }
  .half.steer { background: var(--accent); color: var(--accent-ink); }
  .half:disabled { opacity: 0.55; cursor: default; }
  .half .k { font-family: var(--font-mono); font-size: var(--fs-11); opacity: 0.75; font-weight: var(--w-regular); }
  .half.steer .k { opacity: 1; }
</style>
