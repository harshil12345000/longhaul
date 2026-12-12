import type { ViewDef } from "../../lib/shell/registry";
import TerminalPage from "./TerminalPage.svelte";

// Reusable pane: `<TerminalPane cwd chatId placement="panel" visible agentCommands />`.
// The dock renders `<TerminalPane placement="dock" />`. `TerminalView` is kept as an alias for older imports.
export { default as TerminalPane } from "./TerminalPane.svelte";
export { default as TerminalView } from "./TerminalPane.svelte";

const view: ViewDef = {
  id: "terminal",
  title: "Terminal",
  icon: "SquareTerminal",
  order: 60,
  placement: "palette",
  keywords: ["shell", "pwsh", "powershell", "console", "command line", "pty"],
  component: TerminalPage,
};
export default view;
