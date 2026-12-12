import type { ViewDef } from "../../lib/shell/registry";
import BrowserPage from "./BrowserPage.svelte";
import { openInBrowser } from "./nav.svelte";

// Reusable pane: `<PreviewPane initialUrl chatId placement="panel" visible />`.
export { default as PreviewPane } from "./PreviewPane.svelte";
export { openInBrowser, browserRequests, devServers } from "./nav.svelte";

const view: ViewDef = {
  id: "browser",
  title: "Browser",
  icon: "Globe",
  order: 70,
  placement: "palette",
  keywords: ["preview", "web", "localhost", "dev server", "page", "url"],
  component: BrowserPage,
  commands: [
    { id: "browser.devserver", title: "Open the dev server in the browser", section: "Browser", run: () => openInBrowser("http://localhost:5173") },
  ],
};
export default view;
