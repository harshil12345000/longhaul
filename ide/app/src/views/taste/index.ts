import type { ViewDef } from "../../lib/shell/registry";
import { app } from "../../lib/state/app.svelte";
import Taste from "./Taste.svelte";
import { lab } from "./lab.svelte";
import { studio } from "./brief.svelte";

const view: ViewDef = {
  id: "taste",
  title: "Style",
  icon: "Palette",
  order: 50,
  placement: "main",
  keywords: ["style", "taste", "brief", "vibe", "references", "principles", "directions", "wording", "copy", "voice", "fine tune", "design tokens"],
  component: Taste,
  commands: [
    { id: "style.brief", title: "Open the style brief", section: "Style", hint: "Vibe, references and principles", run: () => { studio.tab = "brief"; app.open("taste"); } },
    { id: "style.copy", title: "Pick wording", section: "Style", run: () => { studio.tab = "copy"; lab.tab = "copy"; app.open("taste"); } },
    { id: "style.fine", title: "Fine tune design tokens", section: "Style", hint: "Advanced", run: () => { studio.tab = "fine"; lab.tab = "knobs"; app.open("taste"); } },
  ],
};
export default view;
