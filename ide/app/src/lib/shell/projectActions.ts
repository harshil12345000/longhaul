// Shell actions on the shared project list (the store is state/projects.svelte.ts).
import { system } from "../ipc/api";
import { projectId, projects } from "../state/projects.svelte";
import { toast } from "../ui/toast.svelte";
import { app } from "../state/app.svelte";
import { prefs } from "../state/prefs.svelte";
import { viewById } from "./registry";

/**
 * Shows Chats with the composer focused: the first five minutes go straight to typing.
 * Waits two frames so the chat view has mounted after a project switch.
 */
export function startChatting(): void {
  if (!viewById("chat")) return;
  app.open("chat");
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      const el = document.querySelector<HTMLElement>('[data-view="chat"] [data-testid="composer"] textarea, [data-view="chat"] textarea[data-testid="composer"], [data-view="chat"] [data-testid="composer"] [contenteditable="true"]');
      el?.focus();
    }),
  );
}

/** Selects a project and, when its folder opened (not gone), lands in Chats with the composer focused. */
export async function openAndChat(id: string): Promise<void> {
  await projects.select(id);
  const p = projects.list.find((x) => x.id === id);
  if (p && app.cwd && projectId(app.cwd) === p.id) startChatting();
}

/** Hides the demo project (a setting; nothing is deleted). Real projects never show demo rows. */
export function removeDemo(): void {
  prefs.setHideDemo(true);
  for (const p of projects.list.filter((x) => x.demo)) projects.remove(p.id);
  toast({ title: "Demo removed", description: "Watch it again any time from Home." });
}

/** Asks for a folder, adds it to the project list and makes it active. Returns false when cancelled. */
export async function addProject(): Promise<boolean> {
  try {
    const path = await system.pickFolder();
    if (!path) return false;
    const p = projects.add(path);
    await openAndChat(p.id);
    return true;
  } catch (e) {
    toast({ kind: "danger", title: "Could not add the project", description: e instanceof Error ? e.message : String(e) });
    return false;
  }
}

/**
 * Opens a job where it lives: its chat when one is linked (the chat shows the job), else the `#runs` deep link.
 * Every job list (sidebar Jobs filter, Home's Tonight strip, the project overview, Inbox) calls this.
 */
export async function openJob(run: string): Promise<void> {
  const { jobs } = await import("../state/jobs.svelte");
  app.activeRun = run;
  const chat = jobs.chatForJob(run);
  if (chat && viewById("chat")) {
    app.open("chat");
    window.dispatchEvent(new CustomEvent("longhaul:open-chat", { detail: { id: chat } }));
    return;
  }
  app.open("runs");
}
