import type { ViewDef } from "../../lib/shell/registry";
import Library from "./Library.svelte";

const view: ViewDef = {
  id: "library",
  title: "Library",
  icon: "Library",
  order: 60,
  placement: "main",
  keywords: ["skills", "plugins", "connectors", "mcp", "agents", "subagents", "new skill"],
  component: Library,
};
export default view;
