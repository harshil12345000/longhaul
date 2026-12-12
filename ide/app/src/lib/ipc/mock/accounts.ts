// Browser (demo) build only: provider accounts. Never loaded in the real app (see ../index.ts), so the real app
// never shows these. Demo: Claude Default, Codex Default, Claude work, Claude personal (signed out).
// `?accounts=one` shows a single account (no account row in the picker, no label on the pill).
import { call, isTauri, registerMock, type MockChannel } from "../index";
import type { AccountStatus, AccountUsage, ChatInfo, ProviderAccount, TermExit, TermInfo } from "../gen";

const params = typeof location !== "undefined" ? new URLSearchParams(location.search) : new URLSearchParams();
const one = params.get("accounts") === "one";

let list: ProviderAccount[] = one
  ? [{ id: "claude-default", kind: "claude", label: "Default", config_dir: null, signed_in: true, email: "default@example.com" }]
  : [
      { id: "claude-default", kind: "claude", label: "Default", config_dir: null, signed_in: true, email: "default@example.com" },
      // Codex prints no address, so none is shown (the real CLI behaves the same).
      { id: "codex-default", kind: "codex", label: "Default", config_dir: null, signed_in: true, email: null },
      { id: "claude-7f3a91c2", kind: "claude", label: "work", config_dir: "C:/Users/you/AppData/Roaming/dev.longhaul.app/accounts/claude-7f3a91c2", signed_in: true, email: "work@example.com" },
      { id: "claude-2b8e04d1", kind: "claude", label: "personal", config_dir: "C:/Users/you/AppData/Roaming/dev.longhaul.app/accounts/claude-2b8e04d1", signed_in: false, email: null },
    ];

const fail = (message: string): never => {
  throw new Error(message);
};
const find = (id: unknown) => list.find((a) => a.id === id) ?? fail("That account is no longer set up. Pick another one.");
const isDefault = (id: unknown) => id === "claude-default" || id === "codex-default";
const enc = new TextEncoder();

function checkLabel(kind: string, label: string, exceptId?: string) {
  const l = label.trim();
  if (!l) fail("Give the account a name.");
  if ([...l].length > 40) fail("Use a name of at most 40 characters.");
  if (l.toLowerCase() === "default") fail("\"Default\" is the name of the sign in the app already uses. Pick another name.");
  if (list.some((a) => a.kind === kind && a.id !== exceptId && a.label.toLowerCase() === l.toLowerCase()))
    fail(`You already have a ${kind === "codex" ? "Codex" : "Claude Code"} account called "${l}".`);
  return l;
}

// Registered after ../index.ts has finished loading (the mocks are imported from it).
queueMicrotask(() => {
if (isTauri) return; // the real app never answers from this file
registerMock("accounts_list", () => list.map((a) => ({ ...a })));

registerMock("account_add", (a): ProviderAccount => {
  const kind = a.kind === "codex" ? "codex" : "claude";
  const label = checkLabel(kind, String(a.label ?? ""));
  const id = `${kind}-${Math.random().toString(16).slice(2, 10)}`;
  const acc: ProviderAccount = { id, kind, label, config_dir: `C:/Users/you/AppData/Roaming/dev.longhaul.app/accounts/${id}`, signed_in: false, email: null };
  list = [...list, acc];
  return acc;
});

registerMock("account_rename", (a): ProviderAccount => {
  if (isDefault(a.id)) fail("The default sign in keeps its name.");
  const acc = find(a.id);
  acc.label = checkLabel(acc.kind, String(a.label ?? ""), acc.id);
  return { ...acc };
});

registerMock("account_remove", (a) => {
  if (isDefault(a.id)) fail("The default sign in belongs to the CLI and cannot be removed here.");
  find(a.id);
  list = list.filter((x) => x.id !== a.id);
});

registerMock("account_status", async (a): Promise<AccountStatus> => {
  const acc = find(a.id);
  await new Promise((r) => setTimeout(r, 250));
  // Demo emails are fictional. A Codex account has none (the CLI prints no address); a new account gets one once signed in.
  const email = acc.signed_in && acc.kind === "claude" ? (acc.email ?? `${acc.label.toLowerCase().replace(/[^a-z0-9]+/g, "")}@example.com`) : null;
  return acc.signed_in ? { signed_in: true, detail: "Signed in.", email } : { signed_in: false, detail: "Not signed in. Use Sign in.", email: null };
});

registerMock("account_login", (a): TermInfo => {
  const acc = find((a.args as { id: string }).id);
  const data = a.onData as MockChannel<Uint8Array>;
  const exit = a.onExit as MockChannel<TermExit>;
  const cmd = acc.kind === "codex" ? "codex login" : "claude auth login";
  const say = (t: string, ms: number) => setTimeout(() => data.send(enc.encode(t)), ms);
  say(`PS C:\\Users\\you> ${cmd}\r\n`, 60);
  say("Opening your browser to sign in...\r\n", 400);
  say("\x1b[90m(Preview: no real sign in happens in the browser build.)\x1b[0m\r\n", 700);
  setTimeout(() => {
    acc.signed_in = true;
    data.send(enc.encode("\x1b[32mLogin successful.\x1b[0m\r\n"));
    exit.send({ code: 0 });
  }, 1600);
  return { term_id: `login-${acc.id}`, shell: "pwsh", pid: 7000 };
});

registerMock("accounts_usage", (): AccountUsage[] =>
  one
    ? []
    : [
        { account_id: "claude-default", window: "five_hour", status: "allowed", utilization: 0.42, resets_at: Math.floor(Date.now() / 1000) + 7200, at: Date.now() },
        { account_id: "claude-7f3a91c2", window: "five_hour", status: "allowed_warning", utilization: 0.86, resets_at: Math.floor(Date.now() / 1000) + 3600, at: Date.now() },
      ],
);

registerMock("chat_continue_on", async (a): Promise<ChatInfo> => {
  const acc = find(a.accountId);
  if (acc.kind !== "claude") fail(`A conversation cannot move from Claude to Codex. Start a new chat on Codex · ${acc.label} with your last request instead.`);
  const info = await call<ChatInfo>("chat_start", {
    opts: { cwd: "", model: null, effort: null, permission_mode: null, resume_session: null, append_system_prompt: null, allowed_tools: [], add_dirs: [], lean: false, account_id: acc.id },
    onEvent: a.onEvent,
  });
  return info;
});
});
