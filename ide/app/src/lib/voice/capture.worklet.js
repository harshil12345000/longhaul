// Runs on the audio thread while the microphone is open. Collects 128 sample blocks into 100 ms chunks
// (the context runs at 16 kHz) and hands each chunk to the page. Nothing else: no analysis, no timers.
class LonghaulCapture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.size = Math.round(sampleRate / 10);
    this.buf = new Float32Array(this.size);
    this.at = 0;
  }
  process(inputs) {
    const ch = inputs[0] && inputs[0][0];
    if (!ch) return true;
    let i = 0;
    while (i < ch.length) {
      const n = Math.min(ch.length - i, this.size - this.at);
      this.buf.set(ch.subarray(i, i + n), this.at);
      this.at += n;
      i += n;
      if (this.at === this.size) {
        const out = this.buf;
        this.port.postMessage(out, [out.buffer]);
        this.buf = new Float32Array(this.size);
        this.at = 0;
      }
    }
    return true;
  }
}
registerProcessor("longhaul-capture", LonghaulCapture);
