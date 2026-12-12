import { fromDirs } from "../../lib/taskfs.mjs";
// From the pilot: an LRU cache with TTL, statistics and serialization across 3 files.
export default { id: "T1", slug: "lru", kind: "small", title: "LRU cache with TTL, stats and serialization", timeoutMin: 20, ...fromDirs(import.meta.url) };
