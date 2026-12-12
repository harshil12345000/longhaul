// The speech engine worker. Reads the model from the app's private storage, runs Moonshine on
// onnxruntime-web (WASM, one thread) and answers transcribe requests in order. Never touches the network:
// the WASM runtime ships inside the app and the model is read from disk.
/// <reference lib="webworker" />
import * as ort from "onnxruntime-web/wasm";
import wasmUrl from "onnxruntime-web/ort-wasm-simd-threaded.wasm?url";
import { MODEL, storedName } from "./model.manifest";
import { TokenDecoder, transcribeIds, type OrtLike, type SessionLike } from "./moonshine";
import { cleanWords } from "./voice.logic";

ort.env.wasm.numThreads = 1;
ort.env.wasm.proxy = false;
ort.env.wasm.wasmPaths = { wasm: wasmUrl };
ort.env.logLevel = "error";

let enc: SessionLike | null = null;
let dec: SessionLike | null = null;
let tok: TokenDecoder | null = null;
let queue: Promise<void> = Promise.resolve();

const post = (m: unknown) => (self as unknown as DedicatedWorkerGlobalScope).postMessage(m);

async function read(name: string): Promise<File> {
  let d = await navigator.storage.getDirectory();
  for (const part of ["voice", MODEL.id]) d = await d.getDirectoryHandle(part);
  return (await d.getFileHandle(name)).getFile();
}

async function load(): Promise<void> {
  let files: File[];
  try {
    files = await Promise.all(MODEL.files.map((f) => read(storedName(f))));
  } catch (e) {
    post({ type: "error", missing: true, message: e instanceof Error ? e.message : String(e) });
    return;
  }
  try {
    const opts = { executionProviders: ["wasm"], graphOptimizationLevel: "all" as const };
    const [e, d, t] = await Promise.all([
      files[0].arrayBuffer().then((b) => ort.InferenceSession.create(new Uint8Array(b), opts)),
      files[1].arrayBuffer().then((b) => ort.InferenceSession.create(new Uint8Array(b), opts)),
      files[2].text(),
    ]);
    enc = e as unknown as SessionLike;
    dec = d as unknown as SessionLike;
    tok = new TokenDecoder(t);
    post({ type: "loaded" });
  } catch (e) {
    post({ type: "error", message: e instanceof Error ? e.message : String(e) });
  }
}

self.onmessage = (ev: MessageEvent<{ type: "load" } | { type: "transcribe"; id: number; pcm: Float32Array }>) => {
  const m = ev.data;
  if (m.type === "load") {
    void load();
    return;
  }
  queue = queue.then(async () => {
    try {
      if (!enc || !dec || !tok) throw new Error("The model is not loaded.");
      const ids = await transcribeIds(ort as unknown as OrtLike, enc, dec, m.pcm);
      post({ type: "result", id: m.id, text: cleanWords(tok.decode(ids)) });
    } catch (e) {
      post({ type: "error", id: m.id, message: e instanceof Error ? e.message : String(e) });
    }
  });
};
