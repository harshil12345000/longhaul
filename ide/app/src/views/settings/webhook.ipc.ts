// "Send a test" for the phone ping. The backend sends the POST, so the
// request goes through a Tauri command. There is no typed wrapper in api.ts yet:
// `notify_webhook_test` is called here through the low level `call`.
//
//   notify_webhook_test(url: String) -> WebhookResult        (posts {title, text}; never code or file contents)

import { call } from "../../lib/ipc/index";

export interface WebhookResult {
  ok: boolean;
  /** The HTTP status the address answered with, when it answered. */
  status: number | null;
  /** Plain words about what went wrong, when `ok` is false. */
  error: string | null;
}

export class WebhookUnavailable extends Error {
  constructor() {
    super("Sending a test is not available in this version of Longhaul yet.");
  }
}

export async function testWebhook(url: string): Promise<WebhookResult> {
  try {
    return await call<WebhookResult>("notify_webhook_test", { url });
  } catch (e) {
    if (/not found|unknown command|no mock registered/i.test(String(e instanceof Error ? e.message : e))) throw new WebhookUnavailable();
    throw e;
  }
}
