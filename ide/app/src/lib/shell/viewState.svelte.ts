// Reactive mirror of the view registry, so the rail, the palette and the main area update when a view loads
// late (after Retry) or fails. registry.ts writes it; components read `viewState`.
import type { ViewDef } from "./registry";

export interface FailedView {
  /** The folder name under src/views. */
  id: string;
  /** Plain message from the import error. */
  error: string;
}

class ViewState {
  list = $state.raw<ViewDef[]>([]);
  failed = $state.raw<FailedView[]>([]);
  loaded = $state(false);
}

export const viewState = new ViewState();
