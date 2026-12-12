import type { ViewDef } from "../../lib/shell/registry";
import { app } from "../../lib/state/app.svelte";
import ChatView from "./ChatView.svelte";
import { chats } from "./chat.svelte";

async function newChat() {
  app.open("chat");
  await chats.newChat();
}

// Home's "Start a long-horizon chat": a new chat with Long-horizon on (turning it on starts nothing).
if (typeof window !== "undefined") {
  window.addEventListener("longhaul:long-horizon-chat", () => {
    void chats.newChat().then((t) => t?.setLongHorizon(true, false));
  });
}

// Ctrl+N starts a new chat from anywhere (the shell's shortcut list only covers view switching).
if (typeof window !== "undefined") {
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && e.key.toLowerCase() === "n") {
      e.preventDefault();
      void newChat();
    } else if (e.ctrlKey && e.altKey && !e.shiftKey && e.key.toLowerCase() === "b" && app.activeView === "chat") {
      e.preventDefault();
      chats.active?.togglePanel();
    }
  });
}

const view: ViewDef = {
  id: "chat",
  title: "Chats",
  icon: "MessageSquare",
  order: 10,
  placement: "main",
  shortcut: "Ctrl+1",
  keywords: ["claude", "conversation", "ask", "session", "project", "thread"],
  component: ChatView,
  commands: [
    { id: "chat.new", title: "New chat", section: "Chat", keys: "Ctrl+N", run: newChat },
    { id: "chat.add-project", title: "Add project...", section: "Chat", hint: "Pick a folder to chat in", run: async () => { app.open("chat"); await chats.addProject(); } },
    { id: "chat.stop", title: "Stop the reply", section: "Chat", keys: "Esc", run: () => chats.active?.interrupt() },
    { id: "chat.panel", title: "Show or hide the chat panel", section: "Chat", keys: "Ctrl+Alt+B", run: () => { app.open("chat"); chats.active?.togglePanel(); } },
  ],
};
export default view;
