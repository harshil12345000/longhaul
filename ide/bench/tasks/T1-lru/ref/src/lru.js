const { CacheError } = require("./errors.js");
const okTtl = (t) => t === undefined || (typeof t === "number" && Number.isFinite(t) && t >= 0);
class LRUCache {
  constructor({ maxSize, ttlMs, now = Date.now, onEvict } = {}) {
    if (!Number.isInteger(maxSize) || maxSize <= 0) throw new CacheError("EINVAL", "maxSize must be a positive integer");
    if (!okTtl(ttlMs)) throw new CacheError("EINVAL", "bad ttlMs");
    this.maxSize = maxSize; this.ttlMs = ttlMs || 0; this.now = now; this.onEvict = onEvict; this.map = new Map();
    this.s = { hits: 0, misses: 0, evictions: 0, expired: 0 };
  }
  _exp(k, e) { if (e.expiresAt !== null && this.now() >= e.expiresAt) { this.map.delete(k); this.s.expired++; this.onEvict && this.onEvict(k, e.value, "expired"); return true; } return false; }
  _setRaw(k, v, expiresAt) { this.map.delete(k); this.map.set(k, { value: v, expiresAt });
    while (this.map.size > this.maxSize) { const [ok, oe] = this.map.entries().next().value; this.map.delete(ok); this.s.evictions++; this.onEvict && this.onEvict(ok, oe.value, "capacity"); } }
  set(k, v, { ttlMs } = {}) { if (!okTtl(ttlMs)) throw new CacheError("EINVAL", "bad ttlMs"); const d = ttlMs === undefined ? this.ttlMs : ttlMs; this._setRaw(k, v, d > 0 ? this.now() + d : null); return this; }
  get(k) { const e = this.map.get(k); if (!e || this._exp(k, e)) { this.s.misses++; return undefined; } this.map.delete(k); this.map.set(k, e); this.s.hits++; return e.value; }
  has(k) { const e = this.map.get(k); return !!e && !this._exp(k, e); }
  delete(k) { return this.map.delete(k); }
  clear() { this.map.clear(); }
  prune() { let n = 0; for (const [k, e] of [...this.map]) if (this._exp(k, e)) n++; return n; }
  get size() { this.prune(); return this.map.size; }
  keys() { this.prune(); return [...this.map.keys()]; }
  stats() { return { ...this.s, size: this.size }; }
}
module.exports = { LRUCache };
