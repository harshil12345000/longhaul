import type { ViewDef } from "../../lib/shell/registry";
import Runs from "./Runs.svelte";

// The Expand view of one job. Not in the rail: a job lives in its chat (the Job tab of the right panel), and this
// view is reached from that tab's Expand button, the sidebar Jobs filter, a notification, or the deep link #runs.
const view: ViewDef = {
  id: "runs",
  title: "Job",
  icon: "ListChecks",
  order: 20,
  placement: "main",
  keywords: ["job", "jobs", "long-horizon", "tasks", "checks", "plan", "night", "budget"],
  component: Runs,
};
export default view;
