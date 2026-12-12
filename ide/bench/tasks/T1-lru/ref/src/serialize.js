const { CacheError } = require("./errors.js"); const { LRUCache } = require("./lru.js");
function toJSON(c) { c.prune(); const entries = []; for (const [k, e] of c.map) { if (typeof k !== "string") throw new CacheError("EKEY", "keys must be strings"); entries.push([k, e.value, e.expiresAt]); } return { maxSize: c.maxSize, entries }; }
function fromJSON(d, { now, onEvict } = {}) {
  if (!d || typeof d !== "object" || d.maxSize === undefined || !Array.isArray(d.entries)) throw new CacheError("EFORMAT", "bad data");
  const c = new LRUCache({ maxSize: d.maxSize, now, onEvict }); const t = c.now();
  for (const en of d.entries) { if (!Array.isArray(en) || en.length !== 3) throw new CacheError("EFORMAT", "bad entry"); const [k, v, x] = en; if (x !== null && t >= x) continue; c._setRaw(k, v, x); }
  return c;
}
module.exports = { toJSON, fromJSON };
