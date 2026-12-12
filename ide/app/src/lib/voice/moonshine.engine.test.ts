// Real engine test: feeds a spoken WAV through the shipped Moonshine code (moonshine.ts) on onnxruntime-web
// and checks the words. Skipped when the model or clip is absent (they are never in the repo).
//
//   VOICE_MODEL_DIR=<folder with onnx/ and tokenizer.json> VOICE_CLIP=<clip.wav> \
//     node --experimental-strip-types --test src/lib/voice/moonshine.engine.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { TokenDecoder, transcribeIds, type OrtLike, type SessionLike } from "./moonshine.ts";
import { parseWav, wordError } from "./voice.logic.ts";
import { MODEL } from "./model.manifest.ts";

const SCRATCH = process.env.VOICE_SCRATCH ?? path.join(os.tmpdir(), "longhaul-voice");
const dir = process.env.VOICE_MODEL_DIR ?? path.join(SCRATCH, "models/onnx-community/moonshine-tiny-ONNX");
const clip = process.env.VOICE_CLIP ?? path.join(SCRATCH, "clip/clip.wav");
const REF = "Please refactor the login function to use async await. Then run the unit tests and fix any failing checks. Finally open a pull request with a short summary of the changes.";
const have = MODEL.files.every((f) => fs.existsSync(path.join(dir, f.path))) && fs.existsSync(clip);

test("moonshine transcribes the developer clip", { skip: have ? false : "model or clip not on this computer" }, async () => {
  const ort = (await import("onnxruntime-web")) as unknown as OrtLike & {
    env: { wasm: { numThreads: number } };
    InferenceSession: { create(b: Uint8Array): Promise<SessionLike> };
  };
  ort.env.wasm.numThreads = 1;
  const read = (p: string) => new Uint8Array(fs.readFileSync(path.join(dir, p)));
  const [enc, dec] = await Promise.all([ort.InferenceSession.create(read(MODEL.files[0].path)), ort.InferenceSession.create(read(MODEL.files[1].path))]);
  const tok = new TokenDecoder(fs.readFileSync(path.join(dir, MODEL.files[2].path), "utf8"));
  const { rate, pcm } = parseWav(fs.readFileSync(clip).buffer as ArrayBuffer);
  assert.equal(rate, 16000);
  const t0 = performance.now();
  const text = tok.decode(await transcribeIds(ort, enc, dec, pcm));
  const ms = performance.now() - t0;
  const err = wordError(REF, text);
  console.log(`moonshine: ${(pcm.length / rate).toFixed(1)} s audio in ${Math.round(ms)} ms, word error ${(err * 100).toFixed(1)}%: ${text}`);
  assert.ok(err <= 0.1, `word error ${err} too high: ${text}`);
  // First words: the first two seconds alone.
  const head = tok.decode(await transcribeIds(ort, enc, dec, pcm.subarray(0, 2 * rate)));
  assert.match(head.toLowerCase(), /refactor/);
});
