// Demo dictation for the plain browser: no microphone, no model, no network. A fake microphone "speaks" two
// phrases (louder chunks, then quiet ones) and a fake engine writes words in proportion to the audio it gets.
// `?mock=empty`: the model is not downloaded yet (first use flow). `?mock=error`: the microphone is refused.
import { isTauri } from "../index";
import { setVoiceBackend, VoiceError, type VoiceBackend } from "../../voice/backend";
import { MODEL_BYTES } from "../../voice/model.manifest";

const scenario = typeof location !== "undefined" ? new URLSearchParams(location.search).get("mock") : null;
const PHRASES = ["Add a test that pins the badge bug down", "then run the checks and tell me what failed"];
let installed = scenario !== "empty";

const backend: VoiceBackend = {
  kind: "demo",
  async modelInfo() {
    return { installed, bytes: installed ? MODEL_BYTES : 0 };
  },
  async download(onProgress, signal) {
    for (let i = 1; i <= 10; i++) {
      await new Promise((r) => setTimeout(r, 60));
      if (signal.aborted) throw new VoiceError("download-failed", "The download was cancelled.");
      onProgress(i / 10);
    }
    installed = true;
  },
  async removeModel() {
    installed = false;
  },
  async loadEngine() {
    await new Promise((r) => setTimeout(r, 120));
    if (!installed) throw new VoiceError("model-missing");
    let phrase = -1;
    let lastLen = Infinity;
    return {
      async transcribe(pcm) {
        await new Promise((r) => setTimeout(r, 40));
        if (pcm.length <= lastLen) phrase++;
        lastLen = pcm.length;
        const words = (PHRASES[phrase % PHRASES.length] ?? "").split(" ");
        const n = Math.max(1, Math.min(words.length, Math.round((pcm.length / 16000) * 3)));
        return words.slice(0, n).join(" ");
      },
      dispose() {},
    };
  },
  async openMic(_deviceId, onChunk) {
    if (scenario === "error") throw new VoiceError("denied", "Permission denied");
    // 100 ms chunks: 2.4 s talk, 1 s pause, 2.6 s talk, then quiet until stopped.
    let i = 0;
    let timer = 0;
    const loud = (k: number) => (k >= 2 && k < 26) || (k >= 36 && k < 62);
    const tick = () => {
      const level = loud(i) ? 0.08 + 0.04 * Math.sin(i) : 0.001;
      const pcm = new Float32Array(1600);
      for (let s = 0; s < pcm.length; s++) pcm[s] = level * Math.SQRT2 * Math.sin(s / 3);
      i++;
      onChunk(pcm);
      timer = window.setTimeout(tick, 100);
    };
    timer = window.setTimeout(tick, 100);
    return { close: () => clearTimeout(timer) };
  },
  async listMics() {
    return [{ id: "demo-mic", label: "Demo microphone" }];
  },
};

queueMicrotask(() => {
  if (isTauri) return; // the real app never uses the demo
  setVoiceBackend(backend);
  // For the UI checks: start from "model not downloaded" without the empty data scenario.
  (window as unknown as { __voiceDemo?: object }).__voiceDemo = { removeModel: () => (installed = false) };
});
