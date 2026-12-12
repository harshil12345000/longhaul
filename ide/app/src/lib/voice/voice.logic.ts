// Dictation logic with no browser in it: the state machine, the speech segmenter, push to talk, where the
// words go in the text, the error words and a WAV reader. Erasable TypeScript only, tested by
// voice.logic.test.ts with `node --experimental-strip-types --test`.

// ---------------------------------------------------------------- state machine

/**
 * idle: nothing open, nothing loaded (after the 60 s grace the worker is gone too).
 * consent: first use, asking to download the model. downloading: the model is coming in.
 * preparing: loading the model and opening the microphone. listening: the microphone is open.
 * transcribing: the microphone is closed, the last words are being written. error: something failed.
 */
export type Phase = "idle" | "consent" | "downloading" | "preparing" | "listening" | "transcribing" | "error";

export type ErrorKind = "no-mic" | "denied" | "model-missing" | "model-failed" | "download-failed" | "busy" | "unsupported";

export type StopReason = "user" | "silence" | "blur" | "release";

export interface VoiceState {
  phase: Phase;
  error: ErrorKind | null;
  /** Detail for the error, in plain words (for example the network message). */
  detail: string;
  /** Hold to talk started this session: releasing the key stops it. */
  hold: boolean;
  /** Why the last session stopped (shown briefly, used by tests). */
  stopped: StopReason | null;
  /** Download progress, 0 to 1. */
  progress: number;
}

export type VoiceEvent =
  | { type: "start"; hold?: boolean; modelReady: boolean }
  | { type: "consent" }
  | { type: "decline" }
  | { type: "progress"; value: number }
  | { type: "downloaded" }
  | { type: "ready" }
  | { type: "fail"; error: ErrorKind; detail?: string }
  | { type: "stop"; reason: StopReason }
  | { type: "lock" }
  | { type: "cancel" }
  | { type: "flushed" }
  | { type: "dismiss" };

export const INITIAL: VoiceState = { phase: "idle", error: null, detail: "", hold: false, stopped: null, progress: 0 };

/** The microphone is open (or about to be): the status bar shows the mic. */
export function micOpen(s: VoiceState): boolean {
  return s.phase === "listening";
}

/** Busy in a way a new start must wait for. */
export function busy(s: VoiceState): boolean {
  return s.phase === "downloading" || s.phase === "preparing" || s.phase === "transcribing";
}

export function voiceStep(s: VoiceState, e: VoiceEvent): VoiceState {
  switch (e.type) {
    case "start":
      if (s.phase === "idle" || s.phase === "error") {
        if (!e.modelReady) return { ...INITIAL, phase: "consent" };
        return { ...INITIAL, phase: "preparing", hold: !!e.hold };
      }
      if (busy(s)) return s.phase === "transcribing" ? { ...s, error: "busy" } : s;
      return s;
    case "consent":
      return s.phase === "consent" ? { ...s, phase: "downloading", progress: 0 } : s;
    case "decline":
      return s.phase === "consent" ? INITIAL : s;
    case "progress":
      return s.phase === "downloading" ? { ...s, progress: Math.max(0, Math.min(1, e.value)) } : s;
    case "downloaded":
      return s.phase === "downloading" ? { ...INITIAL, phase: "preparing" } : s;
    case "ready":
      return s.phase === "preparing" ? { ...s, phase: "listening" } : s;
    case "fail":
      if (s.phase === "idle") return s;
      return { ...INITIAL, phase: "error", error: e.error, detail: e.detail ?? "" };
    case "lock":
      return s.phase === "listening" || s.phase === "preparing" ? { ...s, hold: false } : s;
    case "stop":
      if (e.reason === "release" && !s.hold) return s;
      if (s.phase === "listening") return { ...s, phase: "transcribing", hold: false, stopped: e.reason };
      // Released or stopped before the mic opened: nothing was heard, so nothing to write.
      if (s.phase === "preparing") return { ...INITIAL, stopped: e.reason };
      return s;
    case "flushed":
      return s.phase === "transcribing" ? { ...INITIAL, stopped: s.stopped } : s;
    case "cancel":
      if (s.phase === "downloading") return s; // a download is cancelled with its own button
      return s.phase === "idle" ? s : INITIAL;
    case "dismiss":
      return s.phase === "error" ? INITIAL : { ...s, error: s.error === "busy" ? null : s.error };
  }
}

// ---------------------------------------------------------------- errors in plain words

export function errorText(kind: ErrorKind): { title: string; body: string } {
  switch (kind) {
    case "no-mic":
      return { title: "No microphone found", body: "Plug in a microphone or headset, then try again." };
    case "denied":
      return {
        title: "Longhaul may not use the microphone",
        body: "Allow it in Windows Settings, Privacy and security, Microphone: turn on access for desktop apps. Then try again.",
      };
    case "model-missing":
      return { title: "The voice model is not on this computer", body: "Download it once in Settings, Voice. It stays on this computer." };
    case "model-failed":
      return { title: "The voice model did not start", body: "Remove it in Settings, Voice and download it again." };
    case "download-failed":
      return { title: "The voice model did not download", body: "Check your internet connection and try again. Nothing was kept." };
    case "busy":
      return { title: "Still writing your last words", body: "Wait a moment, then start again." };
    case "unsupported":
      return { title: "Dictation does not work in this window", body: "This window cannot record sound. You can use Windows voice typing with Win+H." };
  }
}

// ---------------------------------------------------------------- segmenter (voice activity)

export interface SegConfig {
  /** Silence that ends a phrase, in ms. */
  endSilenceMs: number;
  /** Longest phrase before it is written anyway, in ms. */
  maxPhraseMs: number;
  /** How often words are refreshed while talking, in ms. */
  interimMs: number;
  /** Silence that closes the microphone, in ms. */
  autoStopMs: number;
  /** Lowest level that counts as speech (RMS, 0 to 1). */
  minLevel: number;
}

export const SEG: SegConfig = { endSilenceMs: 700, maxPhraseMs: 20000, interimMs: 900, autoStopMs: 60000, minLevel: 0.012 };

export interface SegState {
  /** A phrase is open (speech was heard and has not ended). */
  open: boolean;
  phraseMs: number;
  silenceMs: number;
  sinceInterimMs: number;
  /** Time without any speech, for the auto stop. */
  quietMs: number;
  noise: number;
}

export const SEG_INITIAL: SegState = { open: false, phraseMs: 0, silenceMs: 0, sinceInterimMs: 0, quietMs: 0, noise: 0.004 };

export type SegEvent = "begin" | "interim" | "final" | "auto-stop";

/** True when a chunk with this level counts as speech over the current noise floor. */
export function isSpeech(s: SegState, rms: number, cfg: SegConfig = SEG): boolean {
  return rms > Math.max(cfg.minLevel, s.noise * 3);
}

/** Feeds one chunk of audio (its level and length). Returns the new state and what to do now. */
export function segStep(s: SegState, rms: number, ms: number, cfg: SegConfig = SEG): { s: SegState; events: SegEvent[] } {
  const events: SegEvent[] = [];
  const speech = isSpeech(s, rms, cfg);
  const n: SegState = { ...s };
  if (!speech) n.noise = n.noise * 0.95 + rms * 0.05;
  if (speech) {
    n.quietMs = 0;
    n.silenceMs = 0;
    if (!n.open) {
      n.open = true;
      n.phraseMs = 0;
      n.sinceInterimMs = 0;
      events.push("begin");
    }
  } else {
    n.quietMs += ms;
    if (n.open) n.silenceMs += ms;
  }
  if (n.open) {
    n.phraseMs += ms;
    n.sinceInterimMs += ms;
    if (n.silenceMs >= cfg.endSilenceMs || n.phraseMs >= cfg.maxPhraseMs) {
      events.push("final");
      n.open = false;
      n.phraseMs = 0;
      n.silenceMs = 0;
      n.sinceInterimMs = 0;
    } else if (n.sinceInterimMs >= cfg.interimMs) {
      events.push("interim");
      n.sinceInterimMs = 0;
    }
  }
  if (n.quietMs >= cfg.autoStopMs) events.push("auto-stop");
  return { s: n, events };
}

// ---------------------------------------------------------------- push to talk

export interface PttState {
  down: boolean;
  /** When the key last went down (ms). */
  lastDown: number;
  /** Locked on by a double tap: releasing does not stop. */
  locked: boolean;
}

export const PTT_INITIAL: PttState = { down: false, lastDown: -Infinity, locked: false };
export const DOUBLE_TAP_MS = 350;

export type PttAction = "start" | "stop" | "lock" | "release" | null;

/** Key down of the talk combo. `listening` is whether dictation is on right now. */
export function pttDown(p: PttState, now: number, listening: boolean): { p: PttState; action: PttAction } {
  if (p.down) return { p, action: null }; // key repeat
  const quick = now - p.lastDown <= DOUBLE_TAP_MS;
  if (p.locked) return { p: { down: true, lastDown: now, locked: false }, action: "stop" };
  if (listening && quick) return { p: { down: true, lastDown: now, locked: true }, action: "lock" };
  if (listening) return { p: { down: true, lastDown: now, locked: false }, action: "stop" };
  return { p: { down: true, lastDown: now, locked: false }, action: "start" };
}

/** Key up. A release ends a hold, unless a double tap locked dictation on. */
export function pttUp(p: PttState, now: number): { p: PttState; action: PttAction } {
  if (!p.down) return { p, action: null };
  const n = { ...p, down: false };
  if (p.locked) return { p: n, action: null };
  // A quick tap (under the double tap window) keeps listening so a second tap can lock it on.
  if (now - p.lastDown <= DOUBLE_TAP_MS) return { p: n, action: null };
  return { p: n, action: "release" };
}

// ---------------------------------------------------------------- putting words in the text

/** Inserts dictated words at the selection, with a space where one is needed. Returns the text and caret. */
export function insertWords(text: string, start: number, end: number, words: string): { text: string; caret: number } {
  const w = words.trim();
  if (!w) return { text, caret: end };
  const before = text.slice(0, start);
  const after = text.slice(end);
  const lead = before && !/\s$/.test(before) ? " " : "";
  const trail = after && !/^[\s.,;:!?)]/.test(after) ? " " : "";
  const insert = lead + w + trail;
  return { text: before + insert + after, caret: before.length + lead.length + w.length };
}

/** The muted preview: what the text would look like with these interim words at the caret. */
export function previewParts(text: string, caret: number, interim: string): { before: string; words: string; after: string } {
  const before = text.slice(0, caret);
  const w = interim.trim();
  const lead = w && before && !/\s$/.test(before) ? " " : "";
  return { before, words: w ? lead + w : "", after: text.slice(caret) };
}

/** Drops the filler a speech model writes for silence or noise. */
export function cleanWords(s: string): string {
  const t = s.replace(/\s+/g, " ").trim();
  if (/^[.,!?\s-]*$/.test(t)) return "";
  if (/^\[(blank_audio|silence|music|noise)\]$/i.test(t) || /^\((silence|music|noise)\)$/i.test(t)) return "";
  return t;
}

// ---------------------------------------------------------------- audio helpers

/** Root mean square level of a block of samples. */
export function rms(x: Float32Array): number {
  let s = 0;
  for (let i = 0; i < x.length; i++) s += x[i] * x[i];
  return x.length ? Math.sqrt(s / x.length) : 0;
}

/** Joins chunks into one buffer. */
export function concat(chunks: Float32Array[]): Float32Array {
  let n = 0;
  for (const c of chunks) n += c.length;
  const out = new Float32Array(n);
  let o = 0;
  for (const c of chunks) {
    out.set(c, o);
    o += c.length;
  }
  return out;
}

/** Reads a PCM 16 bit WAV file. Stereo is mixed down; the sample rate is returned, not changed. */
export function parseWav(buf: ArrayBuffer): { rate: number; pcm: Float32Array } {
  const v = new DataView(buf);
  let o = 12;
  let fmt = -1;
  let data: [number, number] | null = null;
  while (o + 8 <= v.byteLength) {
    const id = String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3));
    const n = v.getUint32(o + 4, true);
    if (id === "fmt ") fmt = o + 8;
    if (id === "data") {
      data = [o + 8, Math.min(n, v.byteLength - o - 8)];
      break;
    }
    o += 8 + n + (n & 1);
  }
  if (fmt < 0 || !data) throw new Error("not a WAV file");
  const channels = v.getUint16(fmt + 2, true);
  const rate = v.getUint32(fmt + 4, true);
  const bits = v.getUint16(fmt + 14, true);
  if (bits !== 16) throw new Error(`only 16 bit WAV is supported, got ${bits}`);
  const frames = Math.floor(data[1] / 2 / channels);
  const pcm = new Float32Array(frames);
  for (let i = 0; i < frames; i++) {
    let s = 0;
    for (let c = 0; c < channels; c++) s += v.getInt16(data[0] + 2 * (i * channels + c), true);
    pcm[i] = s / channels / 32768;
  }
  return { rate, pcm };
}

/** Word error rate between a reference and a guess, after lower casing and dropping punctuation. */
export function wordError(ref: string, hyp: string): number {
  const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9' ]+/g, " ").split(/\s+/).filter(Boolean);
  const a = norm(ref);
  const b = norm(hyp);
  const d: number[][] = [];
  for (let i = 0; i <= a.length; i++) d.push([i, ...new Array<number>(b.length).fill(0)]);
  for (let j = 1; j <= b.length; j++) d[0][j] = j;
  for (let i = 1; i <= a.length; i++)
    for (let j = 1; j <= b.length; j++) d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
  return a.length ? d[a.length][b.length] / a.length : b.length ? 1 : 0;
}

/** "31.9 MB" from bytes. */
export function formatMB(bytes: number): string {
  return `${(bytes / 1e6).toFixed(bytes >= 1e8 ? 0 : 1)} MB`;
}
