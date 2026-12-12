// "Test it": send one tiny prompt through a provider and report what came back. The backend has no typed wrapper
// for this yet: `provider_test` is called here through the
// low level `call`. The prompt is fixed on the backend; the request carries only names, never a key.
//
//   provider_test(spec: TestSpec) -> TestResult        (Tauri command, snake_case fields)

import { call } from "../../lib/ipc/index";
import type { TestSpec } from "./wizard.logic";

export interface TestResult {
  ok: boolean;
  /** The first words the provider answered with, when it did. */
  reply: string | null;
  took_ms: number;
  /** Plain words about what went wrong, when `ok` is false. */
  error: string | null;
}

/** Thrown when this version of Longhaul cannot run the test at all (the command does not exist). */
export class TestUnavailable extends Error {
  constructor() {
    super("Testing is not available in this version of Longhaul yet. You can still save the provider.");
  }
}

export async function testProvider(spec: TestSpec): Promise<TestResult> {
  try {
    return await call<TestResult>("provider_test", { spec });
  } catch (e) {
    if (/not found|unknown command|no mock registered/i.test(String(e instanceof Error ? e.message : e))) throw new TestUnavailable();
    throw e;
  }
}
