// The real dictation backend. Loaded the first time someone uses the mic, never at start.
// - Model: downloaded only after the person agrees, from the pinned Hugging Face commit, checked by size and
//   SHA-256, kept in the app's own storage (the origin private file system, which lives in the app data
//   folder of WebView2). No network otherwise; with the model installed everything works offline.
// - Engine: a Web Worker running Moonshine on onnxruntime-web (WASM, one thread). Ended by the controller
//   60 s after the last use.
// - Microphone: getUserMedia into a 16 kHz AudioContext and a tiny AudioWorklet that hands over 100 ms chunks.

import workletUrl from "./capture.worklet.js?url&no-inline";
import { MODEL, MODEL_BYTES, fileUrl, storedName } from "./model.manifest";
import { VoiceError, type MicHandle, type MicInfo, type ModelInfo, type VoiceBackend, type VoiceEngine } from "./backend";

const DIR = ["voice", MODEL.id];
const MARKER = "installed.json";

async function modelDir(create: boolean): Promise<FileSystemDirectoryHandle | null> {
  if (!navigator.storage?.getDirectory) throw new VoiceError("unsupported", "This window has no private storage.");
  let d = await navigator.storage.getDirectory();
  for (const name of DIR) {
    try {
      d = await d.getDirectoryHandle(name, { create });
    } catch {
      return null;
    }
  }
  return d;
}

async function modelInfo(): Promise<ModelInfo> {
  const d = await modelDir(false).catch(() => null);
  if (!d) return { installed: false, bytes: 0 };
  let bytes = 0;
  let complete = true;
  for (const f of MODEL.files) {
    try {
      const file = await (await d.getFileHandle(storedName(f))).getFile();
      bytes += file.size;
      if (file.size !== f.bytes) complete = false;
    } catch {
      complete = false;
    }
  }
  let marked = false;
  try {
    await d.getFileHandle(MARKER);
    marked = true;
  } catch {
    /* not finished */
  }
  return { installed: complete && marked, bytes };
}

function hex(buf: ArrayBuffer): string {
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

async function removeModel(): Promise<void> {
  if (!navigator.storage?.getDirectory) return;
  const root = await navigator.storage.getDirectory();
  try {
    await root.removeEntry(DIR[0], { recursive: true });
  } catch {
    /* already gone */
  }
}

async function download(onProgress: (f: number) => void, signal: AbortSignal): Promise<void> {
  await removeModel();
  const d = await modelDir(true);
  if (!d) throw new VoiceError("download-failed", "Could not make the model folder.");
  // Ask the browser engine not to clear this storage when the disk is low (best effort).
  void navigator.storage.persist?.().catch(() => false);
  let done = 0;
  try {
    for (const f of MODEL.files) {
      const res = await fetch(fileUrl(f), { signal, cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer" });
      if (!res.ok || !res.body) throw new VoiceError("download-failed", `The server answered ${res.status}.`);
      const buf = new Uint8Array(f.bytes);
      let at = 0;
      const reader = res.body.getReader();
      for (;;) {
        const { done: end, value } = await reader.read();
        if (end) break;
        if (at + value.length > f.bytes) throw new VoiceError("download-failed", "The file is larger than expected.");
        buf.set(value, at);
        at += value.length;
        onProgress((done + at) / MODEL_BYTES);
      }
      if (at !== f.bytes) throw new VoiceError("download-failed", "The file is smaller than expected.");
      const sum = hex(await crypto.subtle.digest("SHA-256", buf));
      if (sum !== f.sha256) throw new VoiceError("download-failed", "The file did not pass its integrity check.");
      const w = await (await d.getFileHandle(storedName(f), { create: true })).createWritable();
      await w.write(buf);
      await w.close();
      done += f.bytes;
    }
    const m = await (await d.getFileHandle(MARKER, { create: true })).createWritable();
    await m.write(JSON.stringify({ model: MODEL.id, revision: MODEL.revision, at: new Date().toISOString() }));
    await m.close();
    onProgress(1);
  } catch (e) {
    await removeModel();
    if (e instanceof VoiceError) throw e;
    if (signal.aborted) throw new VoiceError("download-failed", "The download was cancelled.");
    throw new VoiceError("download-failed", e instanceof Error ? e.message : String(e));
  }
}

type WorkerReply = { type: "loaded" } | { type: "result"; id: number; text: string } | { type: "error"; id?: number; message: string; missing?: boolean };

async function loadEngine(): Promise<VoiceEngine> {
  const worker = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module", name: "longhaul-voice" });
  const pending = new Map<number, { ok: (t: string) => void; fail: (e: Error) => void }>();
  let nextId = 1;
  let dead = false;
  const loaded = new Promise<void>((ok, fail) => {
    worker.onmessage = (ev: MessageEvent<WorkerReply>) => {
      const m = ev.data;
      if (m.type === "loaded") ok();
      else if (m.type === "result") {
        pending.get(m.id)?.ok(m.text);
        pending.delete(m.id);
      } else if (m.type === "error") {
        const err = new VoiceError(m.missing ? "model-missing" : "model-failed", m.message);
        if (m.id === undefined) fail(err);
        else {
          pending.get(m.id)?.fail(err);
          pending.delete(m.id);
        }
      }
    };
    worker.onerror = (ev) => {
      ev.preventDefault();
      const err = new VoiceError("model-failed", ev.message || "The speech engine stopped.");
      fail(err);
      for (const p of pending.values()) p.fail(err);
      pending.clear();
    };
  });
  worker.postMessage({ type: "load" });
  try {
    await loaded;
  } catch (e) {
    worker.terminate();
    throw e;
  }
  return {
    transcribe(pcm: Float32Array) {
      if (dead) return Promise.reject(new VoiceError("model-failed", "The speech engine was closed."));
      const id = nextId++;
      return new Promise<string>((ok, fail) => {
        pending.set(id, { ok, fail });
        const copy = pcm.slice();
        worker.postMessage({ type: "transcribe", id, pcm: copy }, [copy.buffer]);
      });
    },
    dispose() {
      dead = true;
      worker.terminate();
      for (const p of pending.values()) p.fail(new VoiceError("model-failed", "The speech engine was closed."));
      pending.clear();
    },
  };
}

function micError(e: unknown): VoiceError {
  const name = (e as { name?: string })?.name ?? "";
  const msg = e instanceof Error ? e.message : String(e);
  if (name === "NotAllowedError" || name === "SecurityError" || name === "PermissionDeniedError") return new VoiceError("denied", msg);
  if (name === "NotFoundError" || name === "OverconstrainedError" || name === "DevicesNotFoundError") return new VoiceError("no-mic", msg);
  if (name === "NotReadableError") return new VoiceError("no-mic", "Another app is using the microphone.");
  return new VoiceError("no-mic", msg);
}

async function openMic(deviceId: string, onChunk: (pcm: Float32Array) => void): Promise<MicHandle> {
  if (!navigator.mediaDevices?.getUserMedia || typeof AudioWorkletNode === "undefined") throw new VoiceError("unsupported");
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      audio: { deviceId: deviceId ? { exact: deviceId } : undefined, channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
    });
  } catch (e) {
    throw micError(e);
  }
  const ctx = new AudioContext({ sampleRate: 16000, latencyHint: "interactive" });
  try {
    await ctx.audioWorklet.addModule(workletUrl);
    const src = ctx.createMediaStreamSource(stream);
    const node = new AudioWorkletNode(ctx, "longhaul-capture", { numberOfInputs: 1, numberOfOutputs: 0, channelCount: 1 });
    node.port.onmessage = (ev: MessageEvent<Float32Array>) => onChunk(ev.data);
    src.connect(node);
    if (ctx.state === "suspended") await ctx.resume();
    return {
      close() {
        node.port.onmessage = null;
        try { src.disconnect(); } catch { /* closed */ }
        for (const t of stream.getTracks()) t.stop();
        void ctx.close().catch(() => {});
      },
    };
  } catch (e) {
    for (const t of stream.getTracks()) t.stop();
    void ctx.close().catch(() => {});
    throw new VoiceError("unsupported", e instanceof Error ? e.message : String(e));
  }
}

async function listMics(): Promise<MicInfo[]> {
  if (!navigator.mediaDevices?.enumerateDevices) return [];
  const all = await navigator.mediaDevices.enumerateDevices();
  return all
    .filter((d) => d.kind === "audioinput" && d.deviceId && d.deviceId !== "default" && d.deviceId !== "communications")
    .map((d, i) => ({ id: d.deviceId, label: d.label || `Microphone ${i + 1}` }));
}

export const realBackend: VoiceBackend = { kind: "real", modelInfo, download, removeModel, loadEngine, openMic, listMics };
