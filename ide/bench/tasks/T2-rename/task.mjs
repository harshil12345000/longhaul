import { fromDirs } from "../../lib/taskfs.mjs";
// From the pilot: rename two public functions, move a file (the old one must be gone) and fix two prose bugs.
export default { id: "T2", slug: "rename", kind: "small", title: "Rename, move a file, fix two bugs", timeoutMin: 20, ...fromDirs(import.meta.url) };
