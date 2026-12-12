// Pure logic for Parley: anonymised authors, claim tones, open asks, chatter and collapse signals.
// Erasable TypeScript only (tested with `node --experimental-strip-types --test parley.logic.test.ts`).
import type { Attestation, ClaimStatus, Envelope, EpisodeView, MsgKind, Party, ThreadView, Verifier } from "../../lib/ipc/gen";

export const KIND_WORDS: Record<MsgKind, string> = {
  ask: "Ask", answer: "Answer", handoff: "Task", challenge: "Challenge", steer: "Steer", claim: "Claim", attest: "Checked",
};

/** Authors are shown as a role, never a model or a family (DESIGN 15.3). */
export function partyLabel(p: Party, episodes: EpisodeView[]): string {
  switch (p.type) {
    case "episode": {
      const e = episodes.find((x) => x.eid === p.eid);
      return e ? cap(e.role) : "An agent";
    }
    case "role_at": return `${cap(p.role)} on ${p.oid}`;
    case "obligation": return `Whoever works on ${p.oid}`;
    case "human": return "You";
    case "kernel": return "Kernel";
  }
}

export type ClaimTone = "verified" | "refuted" | "unverifiable" | "opinion" | "pending";

export function claimTone(c: ClaimStatus): ClaimTone {
  if (c.claim.verifier.type === "opinion") return "opinion";
  const o: Attestation | null = c.outcome;
  return o ?? "pending";
}

export const TONE_WORDS: Record<ClaimTone, string> = {
  verified: "Verified", refuted: "Refuted", unverifiable: "Could not check", opinion: "Opinion", pending: "Checking",
};

export function verifierWords(v: Verifier): string {
  switch (v.type) {
    case "file_hash_equals": return `File ${v.path} matches a hash`;
    case "text_in_file": return `${v.path} contains "${v.needle}"`;
    case "obligation_check": return `The check of ${v.oid} passes`;
    case "named_test": return `The named test of ${v.oid} passes`;
    case "opinion": return "Opinion, carries no weight";
  }
}

export function note(m: Envelope): string {
  const b = m.body as Record<string, unknown> | null;
  if (b && typeof b === "object" && !Array.isArray(b)) {
    for (const k of ["note", "question", "text", "next_step"]) if (typeof b[k] === "string") return b[k] as string;
  }
  return "";
}

export interface AskInfo { mid: string; question: string; options: string[]; fallback: string | null; blocking: boolean; }

/** The newest ask to a person that no later message answers. */
export function openAsk(t: ThreadView): AskInfo | null {
  if (!t.open) return null;
  for (let i = t.messages.length - 1; i >= 0; i--) {
    const m = t.messages[i];
    if (m.kind === "answer" && m.from.type === "human") return null;
    if (m.kind === "ask" && m.to.type === "human") {
      const b = (m.body ?? {}) as Record<string, unknown>;
      const options = Array.isArray(b.options) ? b.options.filter((x): x is string => typeof x === "string") : [];
      return { mid: m.mid, question: note(m), options, fallback: typeof b.default === "string" ? b.default : null, blocking: b.blocking === true };
    }
  }
  return null;
}

export function threadTitle(t: ThreadView): string {
  const first = t.messages[0];
  const n = first ? note(first) : "";
  if (n) return n;
  return t.claims[0]?.claim.proposition ?? `Thread ${t.thread}`;
}

/** Rough token count of the words agents exchanged (about 4 characters per token). */
export function messageTokens(t: ThreadView): number {
  let chars = 0;
  for (const m of t.messages) {
    chars += JSON.stringify(m.body ?? "").length;
    for (const c of m.claims) chars += c.proposition.length + c.evidence.reduce((n, e) => n + (e.quote?.length ?? 0), 0);
  }
  return Math.round(chars / 4);
}

/** Talk per unit of work: message tokens over the output tokens of episodes on the same obligation (DESIGN 15.5). */
export function chatterRatio(t: ThreadView, episodes: EpisodeView[]): number | null {
  if (!t.oid) return null;
  const work = episodes.filter((e) => e.oid === t.oid).reduce((n, e) => n + e.usage.output_tokens, 0);
  if (work <= 0) return null;
  return messageTokens(t) / work;
}

export const CHATTER_LIMIT = 0.25;

export interface Signal { kind: "flip" | "cap" | "chatter"; text: string; }

/** Deterministic warnings from DESIGN 15.5 that the UI can see in a thread. */
export function signals(t: ThreadView, episodes: EpisodeView[]): Signal[] {
  const out: Signal[] = [];
  const refuted = new Set(t.claims.filter((c) => c.outcome === "refuted").map((c) => c.claim.cid));
  let sawRefuted = false;
  for (const m of t.messages) {
    if (m.claims.some((c) => refuted.has(c.cid))) sawRefuted = true;
    else if (sawRefuted && m.from.type !== "kernel" && m.from.type !== "human" && (m.kind === "answer" || m.kind === "claim") && m.claims.length === 0 && m.refs.length === 0) {
      out.push({ kind: "flip", text: "An agent kept its position after a fact was disproved, without new evidence. Longhaul ignores that." });
      break;
    }
  }
  if (t.rounds_used >= t.rounds_max) out.push({ kind: "cap", text: "This conversation used every round it was allowed, so nothing changed." });
  const r = chatterRatio(t, episodes);
  if (r !== null && r > CHATTER_LIMIT) out.push({ kind: "chatter", text: `More talk than work: ${Math.round(r * 100)} message tokens per 100 tokens of changes.` });
  return out;
}

function cap(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}
