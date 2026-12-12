import type { ViewDef } from "../../lib/shell/registry";
import { app } from "../../lib/state/app.svelte";
import Review from "./Review.svelte";
import { queue } from "./queue.svelte";

const view: ViewDef = {
  id: "review",
  title: "Inbox",
  icon: "Inbox",
  order: 30,
  placement: "main",
  keywords: ["inbox", "needs you", "review", "decide", "approve", "reject", "looks good", "not quite", "questions", "style"],
  component: Review,
  commands: [
    { id: "review.open", title: "Open the Inbox", section: "Inbox", hint: "Things that need your decision", run: () => app.open("review") },
    { id: "review.send", title: "Resend decisions that did not go through", section: "Inbox", keys: "Ctrl+Enter", run: () => { app.open("review"); queue.send(); } },
  ],
};
export default view;
