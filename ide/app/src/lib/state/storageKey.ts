// localStorage keys are separate for the real app (Tauri) and the plain browser (mock data), so demo folders
// seeded by the browser mocks can never appear in the real window, and the real list never shows in a demo.
import { isTauri } from "../ipc/index";

export function storageKey(name: string): string {
  return `${isTauri ? "longhaul.app." : "longhaul.browser."}${name}`;
}
