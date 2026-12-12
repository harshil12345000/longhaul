// The dictation controller: one per window. The composer attaches itself as the place words go; the mic
// button, the status bar dot and the settings read the state from here.
//
// Resource rules: nothing is loaded at start. The first press loads the backend, then the model in a worker.
// While idle there are no timers and no audio; the worker is ended 60 s after the last use. While listening
// the only work per 100 ms chunk is one level number and the segmenter; words are refreshed about once a
// second, and only when the engine is free.

import { app } from "../state/app.svelte";
import { matches, parseCombo } from "../ui/keys";
import { voiceBackend, VoiceError, type MicHandle, type ModelInfo, type VoiceBackend, type VoiceEngine, type MicInfo } from "./backend";
import { voicePrefs } from "./prefs.svelte";
import {
  INITIAL, SEG_INITIAL, PTT_INITIAL, voiceStep, segStep, pttDown, pttUp, insertWords, rms, concat,
  type VoiceEvent, type VoiceState, type ErrorKind, type StopReason, type SegState, type PttState,
} from "./voice.logic";

export interface DictationTarget {
  text(): string;
  selection(): [number, number];
  /** Puts the new text in the box and the caret at `caret`. */
  replace(next: string, caret: number): void;
  send(): void;
}

/** The worker is ended this long after the last use. */
export const ENGINE_IDLE_MS = 60_000;
/** The window may lose focus this long while listening. */
export const BLUR_STOP_MS = 10_000;
const PREROLL_CHUNKS = 3;

class Voice {
  st = $state<VoiceState>(INITIAL);
  /** Words of the phrase being spoken, not final yet. */
  interim = $state("");
  /** Live microphone level, 0 to 1 (only changes while listening). */
  level = $state(0);
  model = $state<ModelInfo | null>(null);
  mics = $state.raw<MicInfo[]>([]);
  /** The engine is loaded right now (for settings and tests). */
  engineLoaded = $state(false);

  private target: DictationTarget | null = null;
  private backend: VoiceBackend | null = null;
  private engine: VoiceEngine | null = null;
  private enginePromise: Promise<VoiceEngine> | null = null;
  private mic: MicHandle | null = null;
  private seg: SegState = SEG_INITIAL;
  private phrase: Float32Array[] = [];
  private preroll: Float32Array[] = [];
  private gen = 0;
  private interimBusy = false;
  private finals: Promise<void> = Promise.resolve();
  private wrote = false;
  private idleTimer = 0;
  private blurTimer = 0;
  private abort: AbortController | null = null;
  private ptt: PttState = PTT_INITIAL;
  private wantHold = false;
  private keysOn = false;

  // ------------------------------------------------------------- reading

  get phase() {
    return this.st.phase;
  }
  get listening() {
    return this.st.phase === "listening";
  }
  /** The combo that holds to talk. */
  get combo(): string {
    const b = app.settings?.keybindings?.find((k) => k.action === "voice.talk");
    return b && b.keys ? b.keys : voicePrefs.key;
  }

  private step(e: VoiceEvent) {
    this.st = voiceStep(this.st, e);
  }

  async refreshModel(): Promise<ModelInfo> {
    const b = (this.backend ??= await voiceBackend());
    const m = await b.modelInfo().catch(() => ({ installed: false, bytes: 0 }));
    this.model = m;
    return m;
  }

  async refreshMics(): Promise<void> {
    const b = (this.backend ??= await voiceBackend());
    this.mics = await b.listMics().catch(() => []);
  }

  // ------------------------------------------------------------- the composer

  /** The composer calls this on mount. Returns the detach function. */
  attach(t: DictationTarget): () => void {
    this.target = t;
    this.installKeys();
    return () => {
      if (this.target !== t) return;
      this.cancel();
      this.target = null;
      this.removeKeys();
    };
  }

  // ------------------------------------------------------------- start and stop

  /** Mic button or key: start listening (or ask to download first). */
  async start(hold = false): Promise<void> {
    if (!voicePrefs.enabled || !this.target) return;
    if (this.st.phase === "listening" || this.st.phase === "preparing") return;
    this.clearIdle();
    this.wantHold = hold;
    // With the engine loaded the model is known to be there; otherwise look (a few file sizes, no loading).
    const m = this.engine && this.model?.installed ? this.model : await this.refreshModel();
    this.step({ type: "start", hold, modelReady: m.installed });
    if (this.phase === "preparing") await this.prepare();
  }

  /** The person agreed to download the model. */
  async consent(): Promise<void> {
    if (this.st.phase !== "consent") return;
    this.step({ type: "consent" });
    await this.downloadModel(true);
  }

  decline(): void {
    this.step({ type: "decline" });
  }

  /** Downloads the model. From the first use flow (`thenListen`) or from Settings. */
  async downloadModel(thenListen = false): Promise<boolean> {
    const b = (this.backend ??= await voiceBackend());
    const ctl = new AbortController();
    this.abort = ctl;
    if (!thenListen) this.st = { ...INITIAL, phase: "downloading" };
    try {
      await b.download((f) => this.step({ type: "progress", value: f }), ctl.signal);
      this.abort = null;
      await this.refreshModel();
      if (thenListen && this.target) {
        this.step({ type: "downloaded" });
        await this.prepare();
      } else this.st = INITIAL;
      return true;
    } catch (e) {
      this.abort = null;
      await this.refreshModel();
      if (ctl.signal.aborted) this.st = INITIAL;
      else this.st = { ...INITIAL, phase: "error", error: "download-failed", detail: e instanceof Error ? e.message : String(e) };
      return false;
    }
  }

  cancelDownload(): void {
    this.abort?.abort();
  }

  async removeModel(): Promise<void> {
    this.cancel();
    this.disposeEngine();
    const b = (this.backend ??= await voiceBackend());
    await b.removeModel();
    await this.refreshModel();
  }

  private async getEngine(): Promise<VoiceEngine> {
    if (this.engine) return this.engine;
    const b = (this.backend ??= await voiceBackend());
    this.enginePromise ??= b.loadEngine();
    try {
      this.engine = await this.enginePromise;
      this.engineLoaded = true;
      return this.engine;
    } finally {
      this.enginePromise = null;
    }
  }

  private async prepare(): Promise<void> {
    const gen = ++this.gen;
    const b = (this.backend ??= await voiceBackend());
    try {
      // Model and microphone in parallel: the engine loads while the permission prompt is up.
      const enginePromise = this.getEngine();
      const mic = await b.openMic(voicePrefs.micId, (pcm) => this.onChunk(pcm, gen));
      if (gen !== this.gen || this.st.phase !== "preparing") {
        mic.close();
        void enginePromise.catch(() => {});
        return;
      }
      this.mic = mic;
      await enginePromise;
      if (gen !== this.gen || this.st.phase !== "preparing") {
        this.closeMic();
        return;
      }
      this.seg = SEG_INITIAL;
      this.phrase = [];
      this.preroll = [];
      this.interim = "";
      this.wrote = false;
      this.step({ type: "ready" });
      this.installListening();
      void this.refreshMics();
    } catch (e) {
      this.closeMic();
      if (gen !== this.gen) return;
      const kind: ErrorKind = e instanceof VoiceError ? e.kind : "model-failed";
      this.step({ type: "fail", error: kind, detail: e instanceof Error ? e.message : String(e) });
      if (kind === "model-missing") await this.refreshModel();
      this.scheduleIdle();
    }
  }

  /** Stops listening and writes the last words. */
  stop(reason: StopReason = "user"): void {
    const before = this.st.phase;
    this.step({ type: "stop", reason });
    if (this.st.phase === before) return;
    this.removeListening();
    this.closeMic();
    if (before === "preparing") {
      this.gen++;
      this.scheduleIdle();
      return;
    }
    const gen = this.gen;
    if (this.seg.open || this.phrase.length) this.queueFinal(gen);
    void this.finals.then(() => {
      if (gen !== this.gen || this.st.phase !== "transcribing") return;
      this.interim = "";
      this.step({ type: "flushed" });
      if (this.wrote && voicePrefs.sendAfter) this.target?.send();
      this.scheduleIdle();
    });
  }

  /** Esc: closes the microphone and throws the words away. */
  cancel(): void {
    if (this.st.phase === "idle") return;
    if (this.st.phase === "downloading") return;
    this.gen++;
    this.removeListening();
    this.closeMic();
    this.phrase = [];
    this.interim = "";
    this.step({ type: "cancel" });
    this.scheduleIdle();
  }

  dismiss(): void {
    this.step({ type: "dismiss" });
  }

  toggle(): void {
    if (this.st.phase === "listening") this.stop("user");
    else if (this.st.phase === "preparing" || this.st.phase === "consent") this.cancel();
    else void this.start(false);
  }

  // ------------------------------------------------------------- audio

  private onChunk(pcm: Float32Array, gen: number) {
    if (gen !== this.gen || this.st.phase !== "listening") return;
    const level = rms(pcm);
    // Speech sits around 0.02 to 0.2 RMS; a square root curve makes quiet voices visible on the meter.
    this.level = Math.min(1, Math.sqrt(level / 0.2));
    const wasOpen = this.seg.open;
    const r = segStep(this.seg, level, (pcm.length / 16000) * 1000);
    this.seg = r.s;
    let used = false;
    const take = () => {
      if (!used) this.phrase.push(pcm);
      used = true;
    };
    for (const ev of r.events) {
      if (ev === "begin") {
        this.phrase = [...this.preroll, pcm];
        this.preroll = [];
        used = true;
      } else if (ev === "interim") {
        take();
        this.queueInterim(gen);
      } else if (ev === "final") {
        take();
        this.queueFinal(gen);
      } else if (ev === "auto-stop") this.stop("silence");
    }
    if (used) return;
    if (wasOpen || this.seg.open) this.phrase.push(pcm);
    else {
      // Keep a little audio from before speech starts, so the first syllable is not cut.
      this.preroll.push(pcm);
      if (this.preroll.length > PREROLL_CHUNKS) this.preroll.shift();
    }
  }

  private queueInterim(gen: number) {
    if (this.interimBusy || !this.engine) return;
    const pcm = concat(this.phrase);
    this.interimBusy = true;
    const phraseAt = this.phrase.length;
    this.engine
      .transcribe(pcm)
      .then((text) => {
        // Only show it if this phrase is still the one being spoken.
        if (gen === this.gen && this.st.phase === "listening" && this.phrase.length >= phraseAt) this.interim = text;
      })
      .catch(() => {})
      .finally(() => (this.interimBusy = false));
  }

  private queueFinal(gen: number) {
    const chunks = this.phrase;
    this.phrase = [];
    this.seg = { ...this.seg, open: false, phraseMs: 0, silenceMs: 0, sinceInterimMs: 0 };
    if (!chunks.length || !this.engine) return;
    const pcm = concat(chunks);
    const engine = this.engine;
    this.finals = this.finals.then(async () => {
      try {
        const text = await engine.transcribe(pcm);
        if (gen !== this.gen) return;
        this.interim = "";
        if (text && this.target) {
          const [s, e] = this.target.selection();
          const r = insertWords(this.target.text(), s, e, text);
          this.target.replace(r.text, r.caret);
          this.wrote = true;
        }
      } catch (err) {
        if (gen !== this.gen) return;
        this.removeListening();
        this.closeMic();
        this.step({ type: "fail", error: "model-failed", detail: err instanceof Error ? err.message : String(err) });
      }
    });
  }

  private closeMic() {
    this.mic?.close();
    this.mic = null;
    this.level = 0;
  }

  // ------------------------------------------------------------- engine lifetime

  private scheduleIdle() {
    this.clearIdle();
    if (!this.engine && !this.enginePromise) return;
    this.idleTimer = window.setTimeout(() => {
      this.idleTimer = 0;
      if (this.st.phase === "idle" || this.st.phase === "error") this.disposeEngine();
    }, ENGINE_IDLE_MS);
  }

  private clearIdle() {
    if (this.idleTimer) clearTimeout(this.idleTimer);
    this.idleTimer = 0;
  }

  private disposeEngine() {
    this.clearIdle();
    this.engine?.dispose();
    this.engine = null;
    this.engineLoaded = false;
  }

  // ------------------------------------------------------------- listeners (only while listening)

  private onBlur = () => {
    if (this.blurTimer) return;
    this.blurTimer = window.setTimeout(() => {
      this.blurTimer = 0;
      if (this.st.phase === "listening") this.stop("blur");
    }, BLUR_STOP_MS);
  };
  private onFocus = () => {
    if (this.blurTimer) clearTimeout(this.blurTimer);
    this.blurTimer = 0;
  };
  private onEsc = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    if (this.st.phase === "idle" || this.st.phase === "downloading") return;
    e.preventDefault();
    e.stopPropagation();
    if (this.st.phase === "error") this.dismiss();
    else this.cancel();
  };

  private installListening() {
    window.addEventListener("blur", this.onBlur);
    window.addEventListener("focus", this.onFocus);
    if (!document.hasFocus()) this.onBlur();
  }

  private removeListening() {
    window.removeEventListener("blur", this.onBlur);
    window.removeEventListener("focus", this.onFocus);
    this.onFocus();
  }

  // ------------------------------------------------------------- push to talk (installed while a composer is on screen)

  private onKeyDown = (e: KeyboardEvent) => {
    this.onEsc(e);
    if (e.defaultPrevented || !voicePrefs.enabled || !matches(e, this.combo)) return;
    e.preventDefault();
    if (e.repeat) return;
    const live = this.st.phase === "listening" || this.st.phase === "preparing";
    const r = pttDown(this.ptt, performance.now(), live);
    this.ptt = r.p;
    if (r.action === "start") void this.start(true);
    else if (r.action === "stop") this.stop("user");
    else if (r.action === "lock") this.step({ type: "lock" });
  };

  private onKeyUp = (e: KeyboardEvent) => {
    if (!this.ptt.down) return;
    const c = parseCombo(this.combo);
    const mainKey = c.key === " " ? e.code === "Space" : e.key.toLowerCase() === c.key;
    const modUp = (c.ctrl && e.key === "Control") || (c.alt && e.key === "Alt") || (c.shift && e.key === "Shift") || (c.meta && e.key === "Meta");
    if (!mainKey && !modUp) return;
    const r = pttUp(this.ptt, performance.now());
    this.ptt = r.p;
    if (r.action === "release") this.stop("release");
    else if (this.wantHold && this.st.phase === "listening" && !this.ptt.locked) {
      // A quick tap: keep listening as a click session (the next press stops it).
      this.step({ type: "lock" });
    }
  };

  private installKeys() {
    if (this.keysOn) return;
    this.keysOn = true;
    window.addEventListener("keydown", this.onKeyDown, true);
    window.addEventListener("keyup", this.onKeyUp, true);
  }

  private removeKeys() {
    if (!this.keysOn) return;
    this.keysOn = false;
    window.removeEventListener("keydown", this.onKeyDown, true);
    window.removeEventListener("keyup", this.onKeyUp, true);
    this.ptt = PTT_INITIAL;
  }
}

export const voice = new Voice();
