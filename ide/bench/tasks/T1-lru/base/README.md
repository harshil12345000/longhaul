# tiny-lru

A small in-memory LRU cache with time-to-live, statistics and serialization. Plain CommonJS, no dependencies.
`npm test` (which is `node --test`) runs the tests in `test/`.

The code goes in three files:

- `src/errors.js` exports `CacheError`.
- `src/lru.js` exports `LRUCache`.
- `src/serialize.js` exports `toJSON(cache)` and `fromJSON(data, options)`.

## CacheError

`class CacheError extends Error`. `new CacheError(code, message)`. It has `name === "CacheError"` and a `code`
property. `err instanceof CacheError` and `err instanceof Error` are both true. Codes used: `EINVAL`, `EFORMAT`, `EKEY`.

## LRUCache

`new LRUCache({ maxSize, ttlMs, now, onEvict })`

- `maxSize` is required and must be a positive integer, otherwise the constructor throws `CacheError` with code `EINVAL`.
- `ttlMs` is the default time to live in milliseconds. `0` or missing means entries never expire. A negative or
  non-number `ttlMs` throws `CacheError` `EINVAL`.
- `now` is a clock function returning milliseconds; default `Date.now`. All expiry decisions use it.
- `onEvict(key, value, reason)` is called when an entry is removed by the cache itself: `reason` is `"capacity"` when it
  is pushed out by a newer entry, `"expired"` when it is found expired. It is NOT called for `delete()` or `clear()`,
  nor when `set()` overwrites an existing key.

Methods:

- `set(key, value, { ttlMs } = {})` stores the value and makes it the most recently used. A per-entry `ttlMs`
  overrides the default (`0` means this entry never expires). Returns the cache (chainable). If the cache is then over
  `maxSize`, the least recently used entry is evicted.
- `get(key)` returns the value or `undefined`. A hit makes the entry the most recently used.
- `has(key)` returns a boolean. It does NOT change recency and does NOT count as a hit or miss.
- `delete(key)` returns true if an entry was removed.
- `clear()` removes everything (statistics are kept).
- `size` (getter) is the number of live (non-expired) entries.
- `keys()` returns an array of live keys from least to most recently used.
- `prune()` removes every expired entry now and returns how many it removed.

Expiry: an entry stored at time `t` with ttl `d > 0` is expired when `now() >= t + d`. Expired entries behave as if
absent everywhere (`get`, `has`, `size`, `keys`) and are removed lazily when found; each removal of an expired entry
counts once in `stats().expired` and calls `onEvict` with `"expired"`.

## Statistics

`stats()` returns `{ hits, misses, evictions, expired, size }`. `get` of a missing or expired key is a miss.
`evictions` counts capacity evictions only.

## Serialization

- `toJSON(cache)` returns `{ maxSize, entries }` where `entries` is an array of `[key, value, expiresAt]` from least to
  most recently used, skipping expired entries. `expiresAt` is the absolute time in ms or `null` for no expiry.
  All keys must be strings; any other key makes `toJSON` throw `CacheError` `EKEY`.
- `fromJSON(data, { now, onEvict } = {})` builds a new `LRUCache` with the same `maxSize` and entries in the same order
  (the last entry is the most recently used), keeping each `expiresAt`. Entries already expired at load time are
  skipped. Malformed input (not an object, missing `maxSize`, `entries` not an array, an entry that is not a
  3-element array) throws `CacheError` `EFORMAT`.
