import type { ViewDef } from "../../lib/shell/registry";
import Welcome from "./Welcome.svelte";

const view: ViewDef = {
  id: "welcome",
  title: "Home",
  icon: "House",
  order: 100,
  placement: "main",
  keywords: ["start", "home", "onboarding", "providers", "demo"],
  component: Welcome,
};
export default view;
