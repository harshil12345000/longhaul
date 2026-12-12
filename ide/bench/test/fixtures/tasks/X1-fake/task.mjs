import { fromDirs } from "../../../../lib/taskfs.mjs";
// The self tests' fake task. ref/ is the right answer; half/ fails the empty list case.
export default { id: "X1", slug: "fake", kind: "small", title: "Fake task for self tests", timeoutMin: 2, ...fromDirs(import.meta.url) };
