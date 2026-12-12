// Moonshine tiny speech to text: encoder, then a greedy decoder with a key/value cache, then a small token
// decoder. Runs on onnxruntime-web (the worker) or its Node build (the engine test); both pass the `ort`
// module in, so this file never imports a runtime itself. Erasable TypeScript only.
//
// Model: onnx-community/moonshine-tiny-ONNX (MIT). Inputs are raw 16 kHz mono samples, no feature step.

/** The small part of the onnxruntime API this file uses. */
export interface OrtLike {
  Tensor: new (type: string, data: unknown, dims: readonly number[]) => TensorLike;
}
export interface TensorLike {
  data: unknown;
  dims: readonly number[];
}
export interface SessionLike {
  run(feeds: Record<string, TensorLike>): Promise<Record<string, TensorLike>>;
}

const LAYERS = 6;
const HEADS = 8;
const HEAD_DIM = 36;
const BOS = 1;
const EOS = 2;
export const SAMPLE_RATE = 16000;

/** Turns the ids of tokenizer.json into text. Only the vocabulary is kept (the merges are not needed to decode). */
export class TokenDecoder {
  private tokens: string[] = [];
  private special = new Set<number>();
  constructor(tokenizerJson: string) {
    const j = JSON.parse(tokenizerJson) as { model: { vocab: Record<string, number> }; added_tokens?: { id: number; content: string; special?: boolean }[] };
    for (const [tok, id] of Object.entries(j.model.vocab)) this.tokens[id] = tok;
    for (const a of j.added_tokens ?? []) {
      this.tokens[a.id] = a.content;
      if (a.special) this.special.add(a.id);
    }
  }
  decode(ids: number[]): string {
    const bytes: number[] = [];
    const enc = new TextEncoder();
    for (const id of ids) {
      if (this.special.has(id)) continue;
      const t = this.tokens[id];
      if (t === undefined) continue;
      const m = /^<0x([0-9A-Fa-f]{2})>$/.exec(t);
      if (m) bytes.push(parseInt(m[1], 16));
      else for (const b of enc.encode(t.replace(/▁/g, " "))) bytes.push(b);
    }
    const s = new TextDecoder().decode(new Uint8Array(bytes));
    return s.startsWith(" ") ? s.slice(1) : s;
  }
}

/** Most tokens the decoder may produce for this much audio (Moonshine's own rule: 6.5 per second). */
export function tokenLimit(samples: number): number {
  return Math.max(8, Math.ceil((samples / SAMPLE_RATE) * 6.5));
}

function argmax(data: Float32Array, offset: number, n: number): number {
  let best = 0;
  let bv = -Infinity;
  for (let i = 0; i < n; i++) {
    const v = data[offset + i];
    if (v > bv) {
      bv = v;
      best = i;
    }
  }
  return best;
}

/** True when the last `n` ids are all the same: the decoder is looping, stop. */
export function looping(ids: number[], n = 8): boolean {
  if (ids.length < n) return false;
  const last = ids[ids.length - 1];
  for (let i = ids.length - n; i < ids.length; i++) if (ids[i] !== last) return false;
  return true;
}

/** Transcribes 16 kHz mono samples to token ids. Short audio is padded to half a second. */
export async function transcribeIds(ort: OrtLike, encoder: SessionLike, decoder: SessionLike, pcm: Float32Array): Promise<number[]> {
  let audio = pcm;
  if (audio.length < SAMPLE_RATE / 2) {
    audio = new Float32Array(SAMPLE_RATE / 2);
    audio.set(pcm);
  }
  const enc = await encoder.run({ input_values: new ort.Tensor("float32", audio, [1, audio.length]) });
  const hidden = enc.last_hidden_state;
  const empty = () => new ort.Tensor("float32", new Float32Array(0), [1, HEADS, 0, HEAD_DIM]);
  const past: Record<string, TensorLike> = {};
  for (let l = 0; l < LAYERS; l++)
    for (const part of ["decoder", "encoder"]) for (const kv of ["key", "value"]) past[`past_key_values.${l}.${part}.${kv}`] = empty();

  const ids: number[] = [];
  let next = BOS;
  const limit = tokenLimit(audio.length);
  for (let step = 0; step < limit; step++) {
    const out = await decoder.run({
      input_ids: new ort.Tensor("int64", BigInt64Array.from([BigInt(next)]), [1, 1]),
      encoder_hidden_states: hidden,
      use_cache_branch: new ort.Tensor("bool", [step > 0], [1]),
      ...past,
    });
    for (let l = 0; l < LAYERS; l++)
      for (const kv of ["key", "value"]) {
        past[`past_key_values.${l}.decoder.${kv}`] = out[`present.${l}.decoder.${kv}`];
        // The cross attention cache is made once, on the first step, and reused after.
        if (step === 0) past[`past_key_values.${l}.encoder.${kv}`] = out[`present.${l}.encoder.${kv}`];
      }
    const logits = out.logits;
    const vocab = logits.dims[logits.dims.length - 1];
    next = argmax(logits.data as Float32Array, (logits.data as Float32Array).length - vocab, vocab);
    if (next === EOS) break;
    ids.push(next);
    if (looping(ids)) break;
  }
  return ids;
}
