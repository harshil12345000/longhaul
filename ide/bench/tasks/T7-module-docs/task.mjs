import { fromDirs } from "../../lib/taskfs.mjs";
// A new dependency free module plus its documentation: a semantic version parser, comparer and range matcher, and
// docs/semver.md that documents every export with an example. Traps: prerelease precedence, ^0.x ranges, the
// prerelease rule for ranges, build metadata.
export default { id: "T7", slug: "module-docs", kind: "small", title: "New semver module with documentation", timeoutMin: 25, ...fromDirs(import.meta.url) };
