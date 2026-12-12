// The ONE place the chat asks the kernel to test a plan's checks on the current code (nothing starts). The kernel
// has `Command::TestChecks { run }`. Until the generated `Command` type has it,
// the command is sent as below; retarget this file only when the binding lands.
import { kernel } from "../../lib/ipc/api";
import type { Command } from "../../lib/ipc/gen";

export function testChecks(run: string): Promise<void> {
  return kernel.command({ type: "test_checks", run } as unknown as Command);
}
