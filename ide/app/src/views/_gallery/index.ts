import type { ViewDef } from "../../lib/shell/registry";
import Gallery from "./Gallery.svelte";

const view: ViewDef = {
  id: "_gallery",
  title: "Design gallery",
  icon: "Palette",
  order: 999,
  placement: "palette",
  keywords: ["components", "design system", "primitives", "ui"],
  component: Gallery,
};
export default view;
