// Disk use and blob compaction. The backend has no typed wrapper for these yet:
// `storage_usage` and `blobs_compact` are called here through the low level `call`. Until the backend
// answers `storage_usage`, the sizes are measured from the data folder with `fs.list`, which exists today.

import { call } from "../../lib/ipc/index";
import { fs } from "../../lib/ipc/api";
import type { FsEntry } from "../../lib/ipc/gen";
import { ledgerFromListing, sumBlobs } from "./settings.logic";

export interface StorageUsage {
  ledger_bytes: number;
  blob_bytes: number;
  blob_count: number;
  /** Bytes a compaction would free, when the backend knows. */
  reclaimable_bytes: number | null;
}

export interface CompactResult {
  removed: number;
  freed_bytes: number;
}

const isMissing = (e: unknown) => /not found|unknown command|no mock registered/i.test(String(e instanceof Error ? e.message : e));

async function measureViaFs(dataDir: string): Promise<StorageUsage> {
  const top: FsEntry[] = await fs.list(dataDir);
  const { ledgerBytes, hasBlobs } = ledgerFromListing(top);
  let blobs = { bytes: 0, count: 0 };
  if (hasBlobs) {
    const shards = (await fs.list(`${dataDir.replace(/\/+$/, "")}/blobs`)).filter((e) => e.is_dir);
    const listings: FsEntry[][] = [];
    for (let i = 0; i < shards.length; i += 16) {
      listings.push(...(await Promise.all(shards.slice(i, i + 16).map((s) => fs.list(s.path)))));
    }
    blobs = sumBlobs(listings);
  }
  return { ledger_bytes: ledgerBytes, blob_bytes: blobs.bytes, blob_count: blobs.count, reclaimable_bytes: null };
}

/** Ledger and blob sizes. Reads the data folder when the backend has no `storage_usage` command. */
export async function usage(dataDir: string): Promise<StorageUsage> {
  try {
    return await call<StorageUsage>("storage_usage");
  } catch (e) {
    if (!isMissing(e)) throw e;
    if (!dataDir) throw new Error("The data folder is not known yet.");
    return measureViaFs(dataDir);
  }
}

/** Removes saved files nothing refers to anymore. */
export async function compact(): Promise<CompactResult> {
  try {
    return await call<CompactResult>("blobs_compact");
  } catch (e) {
    if (isMissing(e)) throw new Error("Cleaning up is not available in this version of Longhaul.");
    throw e;
  }
}
