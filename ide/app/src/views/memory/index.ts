import type { ViewDef } from "../../lib/shell/registry";
import Memory from "./Memory.svelte";

const view: ViewDef = {
  id: "memory",
  title: "Memory",
  icon: "Brain",
  order: 40,
  placement: "main",
  keywords: ["knowledge", "facts", "project context", "decisions", "preferences", "remember", "forget", "learned"],
  component: Memory,
};
export default view;
