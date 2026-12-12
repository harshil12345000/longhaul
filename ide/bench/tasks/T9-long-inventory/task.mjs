import { fromDirs } from "../../lib/taskfs.mjs";
// The long small-set task: 12 milestones (about 20 to 40 minutes of agent time) building a dependency free
// inventory library with a CLI and docs. Checkpoints are the milestones; traps: money with thousands separators,
// the expiry boundary, reservations counted in "available", replay of reservations, CSV quotes and CRLF, line
// numbers that count the header, ties sorted by SKU, v1 snapshots with string prices, CLI exit codes, docs that
// must list every export.
export default { id: "T9", slug: "long-inventory", kind: "medium", title: "Inventory library in 12 milestones", timeoutMin: 60, ...fromDirs(import.meta.url) };
