import type { ViewDef } from "../../lib/shell/registry";
import ParleyView from "./ParleyView.svelte";

/** The reusable team pane, for the chat right panel: `<TeamPane scope={chatId or jobId} team? onsay? compact? />`. */
export { default as TeamPane } from "./TeamPane.svelte";
export type { Team, TeamAgent, TeamMessage, TeamFact, TeamTopic } from "./team.logic";
export { teamFromRun, emptyTeam } from "./team.logic";

// Team left the rail: it is reached from the Team tab of a chat and from inside a job.
const view: ViewDef = {
  id: "parley",
  title: "Team",
  icon: "MessagesSquare",
  order: 30,
  placement: "palette",
  keywords: ["team", "agents", "subagents", "conversations", "facts", "course corrections", "parley"],
  component: ParleyView,
};
export default view;
