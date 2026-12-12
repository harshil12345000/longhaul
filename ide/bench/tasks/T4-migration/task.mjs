import { fromDirs } from "../../lib/taskfs.mjs";
// A multi file feature with a migration step: schema v1 to v2, a migration script that must also be RUN on the
// repo's own data file (trap: writing the script but never running it), auto migration on load, new tag features.
export default { id: "T4", slug: "migration", kind: "small", title: "Schema v2 feature with a data migration", timeoutMin: 25, ...fromDirs(import.meta.url) };
