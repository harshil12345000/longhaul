import { test } from "node:test";
import assert from "node:assert/strict";
import {
  INITIAL, voiceStep, micOpen, busy, errorText, type VoiceState, type VoiceEvent,
  SEG, SEG_INITIAL, segStep, type SegState, type SegEvent,
  PTT_INITIAL, pttDown, pttUp, DOUBLE_TAP_MS,
  insertWords, previewParts, cleanWords, rms, concat, parseWav, wordError, formatMB,
} from "./voice.logic.ts";
import { MODEL, MODEL_BYTES, fileUrl, storedName } from "./model.manifest.ts";
import { TokenDecoder, looping, tokenLimit } from "./moonshine.ts";

const run = (events: VoiceEvent[], s: VoiceState = INITIAL) => events.reduce(voiceStep, s);

test("click start with the model: preparing, then listening, then transcribing, then idle", () => {
  let s = run([{ type: "start", modelReady: true }]);
  assert.equal(s.phase, "preparing");
  assert.equal(micOpen(s), false);
  s = voiceStep(s, { type: "ready" });
  assert.equal(s.phase, "listening");
  assert.equal(micOpen(s), true);
  s = voiceStep(s, { type: "stop", reason: "user" });
  assert.equal(s.phase, "transcribing");
  assert.equal(busy(s), true);
  s = voiceStep(s, { type: "flushed" });
  assert.equal(s.phase, "idle");
  assert.equal(s.stopped, "user");
});

test("first use asks for consent, downloads with progress, then prepares", () => {
  let s = run([{ type: "start", modelReady: false }]);
  assert.equal(s.phase, "consent");
  s = voiceStep(s, { type: "consent" });
  assert.equal(s.phase, "downloading");
  s = voiceStep(s, { type: "progress", value: 0.4 });
  assert.equal(s.progress, 0.4);
  s = voiceStep(s, { type: "progress", value: 7 });
  assert.equal(s.progress, 1);
  s = voiceStep(s, { type: "downloaded" });
  assert.equal(s.phase, "preparing");
});

test("declining consent goes back to idle and downloads nothing", () => {
  const s = run([{ type: "start", modelReady: false }, { type: "decline" }]);
  assert.deepEqual(s, INITIAL);
});

test("errors carry their kind and are dismissed back to idle", () => {
  for (const error of ["no-mic", "denied", "model-missing", "model-failed", "download-failed", "unsupported"] as const) {
    const s = run([{ type: "start", modelReady: true }, { type: "fail", error, detail: "x" }]);
    assert.equal(s.phase, "error");
    assert.equal(s.error, error);
    assert.equal(voiceStep(s, { type: "dismiss" }).phase, "idle");
    const t = errorText(error);
    assert.ok(t.title.length > 5 && t.body.length > 10);
    assert.doesNotMatch(t.title + t.body, /—|–/); // no dashes as punctuation in copy
  }
  // A failure while idle (late worker message) changes nothing.
  assert.deepEqual(voiceStep(INITIAL, { type: "fail", error: "model-failed" }), INITIAL);
  // Start again from an error is allowed.
  const again = run([{ type: "start", modelReady: true }, { type: "fail", error: "denied" }, { type: "start", modelReady: true }]);
  assert.equal(again.phase, "preparing");
});

test("cancel discards from listening, preparing, consent and transcribing; not during a download", () => {
  const listening = run([{ type: "start", modelReady: true }, { type: "ready" }]);
  assert.deepEqual(voiceStep(listening, { type: "cancel" }), INITIAL);
  assert.deepEqual(run([{ type: "start", modelReady: true }, { type: "cancel" }]), INITIAL);
  assert.deepEqual(run([{ type: "start", modelReady: false }, { type: "cancel" }]), INITIAL);
  const tr = voiceStep(listening, { type: "stop", reason: "user" });
  assert.deepEqual(voiceStep(tr, { type: "cancel" }), INITIAL);
  const dl = run([{ type: "start", modelReady: false }, { type: "consent" }]);
  assert.equal(voiceStep(dl, { type: "cancel" }).phase, "downloading");
});

test("timeouts stop with their reason", () => {
  for (const reason of ["silence", "blur"] as const) {
    const s = run([{ type: "start", modelReady: true }, { type: "ready" }, { type: "stop", reason }]);
    assert.equal(s.phase, "transcribing");
    assert.equal(voiceStep(s, { type: "flushed" }).stopped, reason);
  }
});

test("hold to talk: release stops a hold, but not a click session or a locked one", () => {
  const hold = run([{ type: "start", modelReady: true, hold: true }, { type: "ready" }]);
  assert.equal(voiceStep(hold, { type: "stop", reason: "release" }).phase, "transcribing");
  const click = run([{ type: "start", modelReady: true }, { type: "ready" }]);
  assert.equal(voiceStep(click, { type: "stop", reason: "release" }).phase, "listening");
  const locked = voiceStep(hold, { type: "lock" });
  assert.equal(voiceStep(locked, { type: "stop", reason: "release" }).phase, "listening");
  // Released before the microphone opened: back to idle, nothing to write.
  const early = run([{ type: "start", modelReady: true, hold: true }, { type: "stop", reason: "release" }]);
  assert.equal(early.phase, "idle");
});

test("a start while the last words are written says busy, and dismiss clears it", () => {
  const tr = run([{ type: "start", modelReady: true }, { type: "ready" }, { type: "stop", reason: "user" }]);
  const b = voiceStep(tr, { type: "start", modelReady: true });
  assert.equal(b.phase, "transcribing");
  assert.equal(b.error, "busy");
  assert.equal(voiceStep(b, { type: "dismiss" }).error, null);
});

function feed(levels: [number, number][], s: SegState = SEG_INITIAL) {
  const all: SegEvent[] = [];
  for (const [level, count] of levels) for (let i = 0; i < count; i++) {
    const r = segStep(s, level, 100);
    s = r.s;
    all.push(...r.events);
  }
  return { s, all };
}

test("segmenter: speech begins a phrase, refreshes words, and silence ends it", () => {
  const { all } = feed([[0.002, 5], [0.1, 25], [0.002, 8]]);
  assert.equal(all[0], "begin");
  assert.ok(all.filter((e) => e === "interim").length >= 2);
  assert.equal(all.filter((e) => e === "final").length, 1);
  assert.equal(all.at(-1), "final");
});

test("segmenter: a long phrase is written at the limit; noise alone never begins one", () => {
  const long = feed([[0.1, SEG.maxPhraseMs / 100 + 5]]);
  assert.equal(long.all.filter((e) => e === "final").length, 1);
  const quiet = feed([[0.006, 50]]);
  assert.equal(quiet.all.length, 0);
});

test("segmenter: 60 s without speech asks to close the microphone", () => {
  const { all } = feed([[0.001, SEG.autoStopMs / 100]]);
  assert.ok(all.includes("auto-stop"));
  const talking = feed([[0.001, 590], [0.1, 3], [0.001, 20]]);
  assert.ok(!talking.all.includes("auto-stop"));
});

test("push to talk: hold, tap toggles, double tap locks, next press stops", () => {
  let r = pttDown(PTT_INITIAL, 0, false);
  assert.equal(r.action, "start");
  assert.equal(pttDown(r.p, 30, true).action, null); // key repeat
  // Long hold, then release: stop.
  assert.equal(pttUp(r.p, 1200).action, "release");
  // Quick tap: keeps listening.
  const tapUp = pttUp(r.p, 120);
  assert.equal(tapUp.action, null);
  // Second quick tap: lock.
  r = pttDown(tapUp.p, DOUBLE_TAP_MS - 50, true);
  assert.equal(r.action, "lock");
  const up = pttUp(r.p, 2000);
  assert.equal(up.action, null);
  // Next press stops.
  assert.equal(pttDown(up.p, 5000, true).action, "stop");
  // A slow second press while listening (toggle mode) stops.
  assert.equal(pttDown(tapUp.p, 3000, true).action, "stop");
});

test("words go in at the caret with sensible spaces", () => {
  assert.deepEqual(insertWords("", 0, 0, " run the tests "), { text: "run the tests", caret: 13 });
  assert.deepEqual(insertWords("Please", 6, 6, "run it"), { text: "Please run it", caret: 13 });
  assert.deepEqual(insertWords("ab cd", 3, 3, "x"), { text: "ab x cd", caret: 4 });
  assert.deepEqual(insertWords("Fix it.", 6, 6, "now"), { text: "Fix it now.", caret: 10 });
  assert.deepEqual(insertWords("replace me", 0, 10, "new"), { text: "new", caret: 3 });
  assert.deepEqual(insertWords("same", 4, 4, "  "), { text: "same", caret: 4 });
  assert.deepEqual(previewParts("Hello", 5, "world"), { before: "Hello", words: " world", after: "" });
  assert.deepEqual(previewParts("", 0, ""), { before: "", words: "", after: "" });
});

test("filler for silence is dropped", () => {
  assert.equal(cleanWords(" . "), "");
  assert.equal(cleanWords("[BLANK_AUDIO]"), "");
  assert.equal(cleanWords("  Run   the tests. "), "Run the tests.");
});

test("audio helpers: level, joining, WAV, word error, sizes", () => {
  assert.equal(rms(new Float32Array([0.5, -0.5])), 0.5);
  assert.equal(rms(new Float32Array(0)), 0);
  assert.deepEqual([...concat([new Float32Array([1]), new Float32Array([2, 3])])], [1, 2, 3]);
  const n = 4;
  const buf = new ArrayBuffer(44 + n * 2);
  const v = new DataView(buf);
  const w = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF"); v.setUint32(4, 36 + n * 2, true); w(8, "WAVE"); w(12, "fmt "); v.setUint32(16, 16, true);
  v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, 16000, true); v.setUint32(28, 32000, true);
  v.setUint16(32, 2, true); v.setUint16(34, 16, true); w(36, "data"); v.setUint32(40, n * 2, true);
  v.setInt16(44, 16384, true); v.setInt16(46, -32768, true);
  const r = parseWav(buf);
  assert.equal(r.rate, 16000);
  assert.equal(r.pcm.length, 4);
  assert.equal(r.pcm[0], 0.5);
  assert.equal(r.pcm[1], -1);
  assert.throws(() => parseWav(new ArrayBuffer(12)));
  assert.equal(wordError("run the tests", "Run the tests."), 0);
  assert.equal(wordError("use async await", "use a sync await"), 2 / 3);
  assert.equal(formatMB(MODEL_BYTES), "31.9 MB");
});

test("model manifest: pinned commit, three files, flat stored names", () => {
  assert.match(MODEL.revision, /^[0-9a-f]{40}$/);
  assert.equal(MODEL.files.length, 3);
  for (const f of MODEL.files) {
    assert.match(f.sha256, /^[0-9a-f]{64}$/);
    assert.ok(f.bytes > 1e6);
    assert.ok(fileUrl(f).startsWith(`https://huggingface.co/onnx-community/moonshine-tiny-ONNX/resolve/${MODEL.revision}/`));
    assert.doesNotMatch(storedName(f), /\//);
  }
});

test("token decoder: word marks become spaces, byte tokens join, specials are skipped", () => {
  const tj = JSON.stringify({
    model: { vocab: { "<unk>": 0, "<s>": 1, "</s>": 2, "▁Run": 3, "▁the": 4, "▁test": 5, s: 6, "<0xC3>": 7, "<0xA9>": 8, ".": 9 } },
    added_tokens: [{ id: 0, content: "<unk>", special: true }, { id: 1, content: "<s>", special: true }, { id: 2, content: "</s>", special: true }],
  });
  const d = new TokenDecoder(tj);
  assert.equal(d.decode([1, 3, 4, 5, 6, 9, 2]), "Run the tests.");
  assert.equal(d.decode([3, 7, 8]), "Runé");
  assert.equal(tokenLimit(16000 * 10), 65);
  assert.equal(tokenLimit(100), 8);
  assert.equal(looping([5, 5, 5, 5, 5, 5, 5, 5]), true);
  assert.equal(looping([5, 5, 5, 4, 5, 5, 5, 5]), false);
});
