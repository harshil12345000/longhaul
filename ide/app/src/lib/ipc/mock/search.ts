// Browser-only mock of `chat_search` (search across past chats). Demo data only: it searches the made up Tideline
// sessions the chat mock lists plus a few made up lines from inside those chats, ranked like
// the backend: title or first prompt, then conversation text, then project path; newest first in each group.
// Scenarios from `?mock=`: `empty` (no past chats), `error` (the search fails).
import { call, registerMock } from "../index";
import type { ChatHit, SessionInfo } from "../gen";
import { MOCK_MOBILE, MOCK_REPO, MOCK_WEB } from "./shell";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";

/** Made up lines from inside demo chats, by the last digits of the session id. */
const BODY: Record<string, string> = {
  "1": "The quiet hours rule uses localDay() too, so a reminder due after 22:00 local waits until 07:00 instead.",
  "2": "The scheduler skips a dedupe key that is already queued, so signup and the daily run send one reminder.",
  "4": "Each reminder task gets a check that fails on the base commit, so the night run proves every fix.",
  "21": "Rows show the habit name, the streak in days and a check mark for today, with the time of the last check-in.",
  "31": "The hero says what Tideline does in one sentence and what it never does in the next.",
  "34": "AVIF at three widths keeps the hero sharp and the page 380 KB lighter on phones.",
};

const flat = (s: string) => s.replace(/\s+/g, " ").trim();
const SNIPPET = 160;

function around(text: string, q: string): string {
  const t = flat(text);
  if (t.length <= SNIPPET) return t;
  const at = Math.max(0, t.toLowerCase().indexOf(q));
  const start = Math.max(0, Math.min(at - 40, t.length - (SNIPPET - 2)));
  const body = t.slice(start, start + SNIPPET - 2);
  return `${start > 0 ? "…" : ""}${body}${start + body.length < t.length ? "…" : ""}`;
}

queueMicrotask(() => {
  registerMock("chat_search", async (a): Promise<ChatHit[]> => {
    if (scenario === "error") throw new Error("Could not search past chats.");
    if (scenario === "empty") return [];
    const q = flat(String(a.query ?? "")).toLowerCase();
    const limit = Math.min(50, Math.max(1, Number(a.limit ?? 20)));
    if (q.length < 2) return [];
    const lists = await Promise.all([MOCK_REPO, MOCK_MOBILE, MOCK_WEB].map((cwd) => call<SessionInfo[]>("chat_sessions", { cwd, accountId: null }).catch(() => [])));
    const ranked: Array<{ tier: number; hit: ChatHit }> = [];
    for (const s of lists.flat()) {
      const n = String(parseInt(s.session_id.slice(-12), 16));
      const body = `${s.preview} ${BODY[n] ?? ""}`;
      const account = n === "4" || n === "34" ? "claude-7f3a91c2" : "claude-default";
      const base = { session_id: s.session_id, title: s.title, project_path: s.cwd, when: s.updated_ms, account_id: account };
      if (s.title.toLowerCase().includes(q)) ranked.push({ tier: 0, hit: { ...base, snippet: flat(s.preview) } });
      else if (body.toLowerCase().includes(q)) ranked.push({ tier: 1, hit: { ...base, snippet: around(body, q) } });
      else if (s.cwd.toLowerCase().includes(q)) ranked.push({ tier: 2, hit: { ...base, snippet: flat(s.preview) } });
    }
    ranked.sort((x, y) => x.tier - y.tier || y.hit.when - x.hit.when);
    await new Promise((r) => setTimeout(r, 120));
    return ranked.slice(0, limit).map((r) => r.hit);
  });
});
