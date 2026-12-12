import type { ViewDef } from "../../lib/shell/registry";
import Settings from "./Settings.svelte";

const view: ViewDef = {
  id: "settings",
  title: "Settings",
  icon: "Settings",
  order: 90,
  placement: "main",
  shortcut: "Ctrl+,",
  keywords: ["preferences", "options", "theme", "keybindings", "shortcuts", "providers", "storage", "about", "version"],
  component: Settings,
};
export default view;
