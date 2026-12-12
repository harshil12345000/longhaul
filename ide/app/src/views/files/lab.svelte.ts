// Developer pane lab: shows one right panel pane at a fixed width so the panes can be checked (and screenshot)
// at 360, 600 and 900 px without the chat view. Open it from the palette ("Show the panel panes") or with
// `window.__longhaulPaneLab("files", 360)` in a check.
import { app } from "../../lib/state/app.svelte";

export type LabPane = "changes" | "preview" | "terminal" | "files";

class PaneLab {
  open = $state(false);
  pane = $state<LabPane>("changes");
  width = $state(360);
  show(pane: LabPane = this.pane, width = this.width): void {
    this.pane = pane;
    this.width = width;
    this.open = true;
    app.open("files");
  }
}

export const lab = new PaneLab();

if (typeof window !== "undefined") {
  (window as unknown as { __longhaulPaneLab: (p: LabPane, w: number) => void }).__longhaulPaneLab = (p, w) => lab.show(p, w);
}
