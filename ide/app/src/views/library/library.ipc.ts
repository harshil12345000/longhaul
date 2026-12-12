// Typed calls for the Library page. The real backend (app/src-tauri/src/library) answers `library_list` fast from
// files and caches (it never starts a process); connector states come only from `library_check_connectors` (one
// `claude mcp list`, under a time budget) or `library_check_connector` (one server). In a plain browser
// `ipc/mock/library.ts` answers, and the two checks are mocked here (demo only, never in the app).
import { call, isTauri, registerMock } from "../../lib/ipc";
import type { LibItem, LibKind } from "./library.logic";

/** An older backend without the command ("command ... not found"). The page says so honestly. */
export class NotConnected extends Error {}
function guard<T>(p: Promise<T>): Promise<T> {
  return p.catch((e: unknown) => {
    const m = e instanceof Error ? e.message : String(e);
    if (isTauri && /not found|unknown command/i.test(m)) throw new NotConnected(m);
    throw e;
  });
}

export const libraryApi = {
  /** The raw answer: the Rust `{ items, ... }` (or the demo's page shape). `project` is only for the demo. */
  list: (cwd: string, project: string, refresh = false) => guard(call<unknown>("library_list", { cwd: cwd || null, refresh, project })),
  checkConnectors: (cwd: string) => guard(call<unknown>("library_check_connectors", { cwd: cwd || null })),
  checkConnector: (cwd: string, name: string) => call<unknown>("library_check_connector", { cwd: cwd || null, name }),
  setEnabled: (cwd: string, kind: LibKind, id: string, enabled: boolean) => call<unknown>("library_set_enabled", { cwd: cwd || null, kind, id, enabled }),
  newSkill: (cwd: string, scope: "project" | "user", name: string, description: string, body: string) =>
    call<unknown>("library_new_skill", { cwd: cwd || null, scope, name, description, body }),
};

// Demo only: the checks answer from the mock's own list, with states already in it.
if (!isTauri) {
  queueMicrotask(() => {
    registerMock("library_check_connectors", async (a) => {
      await new Promise((r) => setTimeout(r, 400));
      const lib = (await call<Record<string, unknown>>("library_list", { cwd: a.cwd, project: a.project, refresh: false })) as Record<string, unknown>;
      return { ...lib, connectorsChecked: true, checkedMs: Date.now() };
    });
    registerMock("library_check_connector", async (a) => {
      await new Promise((r) => setTimeout(r, 300));
      const lib = (await call<{ connectors: LibItem[] }>("library_list", { cwd: a.cwd, refresh: false })) as { connectors: LibItem[] };
      const it = lib.connectors.find((c) => c.id === a.name);
      if (!it) throw new Error("That server is not configured here.");
      return { ...it, status: it.status === "unknown" ? "connected" : it.status };
    });
  });
}
