// Calls for the Memory page. In the desktop app they go to the real backend (`memory_list`, `memory_search`,
// `memory_add`, `memory_update`, `memory_remove`, `memory_confirm` in lib/ipc/api.ts: SQLite per project in
// Longhaul's data folder, plus the project's own memory files, read only). In a plain browser the demo mock in
// `ipc/mock/memory.ts` answers the older demo commands, so the page shows a believable graph.
import { call, isTauri } from "../../lib/ipc";
import { memory as memoryCmd } from "../../lib/ipc/api";
import { app } from "../../lib/state/app.svelte";
import { factToItem, graphFromFacts, kindOf } from "./memory.logic";
import type { MemoryGraph, MemoryItem, MemoryType } from "./memory.logic";

export interface MemoryPatch {
  title?: string;
  text?: string;
  pinned?: boolean;
  /** Owner confirmed it is still true after its file changed. */
  confirm?: boolean;
}

/** The real app has no backend command for this ("command ... not found"). The page says so honestly. */
export class NotConnected extends Error {}
function guard<T>(p: Promise<T>): Promise<T> {
  return p.catch((e: unknown) => {
    const m = e instanceof Error ? e.message : String(e);
    if (isTauri && /not found|unknown command/i.test(m)) throw new NotConnected(m);
    throw e;
  });
}

/** What the desktop backend does not have (yet): said plainly instead of pretending. */
const notStored = (what: string) => Promise.reject(new Error(`${what} is not stored in this build yet.`));
const cwd = () => app.cwd ?? "";

async function updateReal(id: string, patch: MemoryPatch): Promise<MemoryItem> {
  if (patch.pinned !== undefined) return notStored("Pinning");
  if (patch.confirm) return factToItem(await memoryCmd.confirm(cwd(), id));
  return factToItem(await memoryCmd.update(cwd(), id, { text: patch.text }));
}

export const memoryApi = {
  /** True when the desktop backend answers (real memory); false for the browser demo. */
  real: isTauri,
  graph: async (project: string): Promise<MemoryGraph> => {
    if (!isTauri) return guard(call<MemoryGraph>("memory_graph", { project }));
    if (!cwd()) return graphFromFacts(project, []);
    return graphFromFacts(project, await guard(memoryCmd.list(cwd())));
  },
  /** Full text search in the backend, best match first (desktop only; the demo filters in the page). */
  search: async (query: string): Promise<string[]> => (await memoryCmd.search(cwd(), query)).map((f) => f.id),
  update: (id: string, patch: MemoryPatch): Promise<MemoryItem> => (isTauri ? updateReal(id, patch) : call<MemoryItem>("memory_update", { id, patch })),
  forget: (id: string): Promise<void> => (isTauri ? memoryCmd.remove(cwd(), id) : call<void>("memory_forget", { id })),
  add: async (type: MemoryType, title: string, text: string): Promise<MemoryItem> =>
    isTauri ? factToItem(await memoryCmd.add(cwd(), { text, kind: kindOf(type) })) : call<MemoryItem>("memory_add", { type, title, text }),
  /** Keep: a proposal becomes memory. */
  approve: async (ids: string[]): Promise<MemoryItem[]> =>
    isTauri ? (await Promise.all(ids.map((id) => memoryCmd.confirm(cwd(), id)))).map(factToItem) : call<MemoryItem[]>("memory_approve", { ids }),
  /** Forget a proposal. */
  dismiss: async (ids: string[]): Promise<void> => {
    if (!isTauri) return call<void>("memory_dismiss", { ids });
    await Promise.all(ids.map((id) => memoryCmd.remove(cwd(), id)));
  },
  /** For the chat's "Memory 5" chip: what this chat or job used, and taking one item out of it. */
  usedIn: (chat: string) => (isTauri ? notStored("Per chat memory use") : call<MemoryItem[]>("memory_used_in", { chat })),
  exclude: (chat: string, id: string) => (isTauri ? notStored("Taking memory out of one chat") : call<void>("memory_exclude", { chat, id })),
  /** Demo only: the desktop app never confirms anything on its own. */
  setAutoApprove: (on: boolean) => (isTauri ? notStored("Auto approve") : call<void>("memory_set_auto_approve", { on })),
};
