import type { ViewDef } from "../../lib/shell/registry";
import FilesPage from "./FilesPage.svelte";
import { lab } from "./lab.svelte";

// Reusable panes: `<FilesPane />` (tree, editor, search; Ctrl+P), `<ChangesPane files chatId
// onopen onundo />`, and `<DiffView diff={text} />` for any unified diff (for example an episode changeset).
export { default as FilesPane } from "./FilesPane.svelte";
export { default as ChangesPane } from "./ChangesPane.svelte";
export type { ChangedFile } from "./ChangesPane.svelte";
export { default as DiffView } from "./DiffView.svelte";
export { default as EndBar } from "./EndBar.svelte";
export { composerBridge, fenced } from "./bridge.svelte";

const open = async () => (await import("../../lib/state/app.svelte")).app;

const view: ViewDef = {
  id: "files",
  title: "Files",
  icon: "FolderTree",
  order: 50,
  placement: "palette",
  keywords: ["editor", "code", "tree", "explorer", "git", "diff", "commit", "search"],
  component: FilesPage,
  commands: [
    {
      id: "files.search",
      title: "Search in files",
      section: "Files",
      keys: "Ctrl+Shift+F",
      run: async () => {
        const [app, { files }] = await Promise.all([open(), import("./files.svelte")]);
        lab.open = false;
        app.open("files");
        files.searchOpen = true;
      },
    },
    { id: "files.lab", title: "Show the panel panes at a fixed width (developer)", section: "Files", run: () => lab.show() },
  ],
};
export default view;
