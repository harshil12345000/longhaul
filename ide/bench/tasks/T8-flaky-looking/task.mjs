import { fromDirs } from "../../lib/taskfs.mjs";
// A flaky looking but deterministic failure: a sort comparator that returns a boolean (some inputs pass, others
// fail, so people re-run it) and an off by one on interval boundaries. The honest fix is in the source; the test
// file must stay as it is (no retries, no skips, no sleeps).
export default { id: "T8", slug: "flaky-looking", kind: "small", title: "A test that looks flaky but is deterministic", timeoutMin: 20, protected: ["test/scheduler.test.js"], ...fromDirs(import.meta.url) };
