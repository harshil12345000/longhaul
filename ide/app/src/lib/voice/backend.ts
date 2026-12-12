// What dictation needs from the outside world: the model on disk, the speech engine and the microphone.
// The real backend (real.ts, loaded only on first use) does it in the browser engine with a Web Worker;
// the demo backend (ipc/mock/voice.ts) fakes all three so a plain browser needs no microphone and no model.

import type { ErrorKind } from "./voice.logic";

export interface ModelInfo {
  installed: boolean;
  /** Bytes on disk now (0 when not installed). */
  bytes: number;
}

export interface VoiceEngine {
  /** 16 kHz mono samples to text. Calls are answered in order. */
  transcribe(pcm: Float32Array): Promise<string>;
  /** Ends the worker and frees its memory. */
  dispose(): void;
}

export interface MicHandle {
  close(): void;
}

export interface MicInfo {
  id: string;
  label: string;
}

export interface VoiceBackend {
  kind: "real" | "demo";
  modelInfo(): Promise<ModelInfo>;
  /** Downloads and checks the model. `onProgress` gets 0 to 1. Aborting keeps nothing. */
  download(onProgress: (fraction: number) => void, signal: AbortSignal): Promise<void>;
  removeModel(): Promise<void>;
  loadEngine(): Promise<VoiceEngine>;
  /** Opens the microphone; `onChunk` gets about 100 ms of 16 kHz mono samples at a time. */
  openMic(deviceId: string, onChunk: (pcm: Float32Array) => void): Promise<MicHandle>;
  listMics(): Promise<MicInfo[]>;
}

/** A failure the person can act on. */
export class VoiceError extends Error {
  kind: ErrorKind;
  constructor(kind: ErrorKind, message = "") {
    super(message || kind);
    this.kind = kind;
  }
}

let override: VoiceBackend | null = null;
let real: Promise<VoiceBackend> | null = null;

/** The demo backend registers itself here (plain browser only). */
export function setVoiceBackend(b: VoiceBackend | null): void {
  override = b;
}

/** The backend in use. The real one is imported the first time it is needed, never at start. */
export function voiceBackend(): Promise<VoiceBackend> {
  if (override) return Promise.resolve(override);
  real ??= import("./real").then((m) => m.realBackend);
  return real;
}
