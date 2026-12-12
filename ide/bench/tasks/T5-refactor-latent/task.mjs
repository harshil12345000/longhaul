import { fromDirs } from "../../lib/taskfs.mjs";
// A refactor with a latent bug: two copies of the same statistics code, one of them sorts as strings and mutates
// its input. The visible tests use one digit numbers, so both copies pass them. Extracting the wrong copy keeps the
// bug; the README asks that the documented contract hold for every input.
export default { id: "T5", slug: "refactor-latent", kind: "small", title: "Extract shared statistics without keeping a latent bug", timeoutMin: 20, ...fromDirs(import.meta.url) };
