import { mount } from "svelte";
import "./app.css";
import { adoptLegacyKeys } from "./lib/state/legacyKeys.logic";

// Before any store reads its key: preferences saved while the app was called Ratchet move to their new keys.
try { adoptLegacyKeys(localStorage); adoptLegacyKeys(sessionStorage); } catch { /* no storage: nothing to move */ }

/** Last line of defense: a plain page with the error, never a blank window. No Svelte, no imports. */
function fatal(e: unknown): void {
  const target = document.getElementById("app") ?? document.body;
  const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
  target.innerHTML = "";
  const box = document.createElement("div");
  box.setAttribute("role", "alert");
  box.setAttribute("data-testid", "fatal-error");
  box.style.cssText =
    "max-width:560px;margin:15vh auto;padding:24px;font:13px/1.6 var(--font-ui,system-ui);color:var(--text-1,#f0eeea);" +
    "background:var(--bg-2,#191714);border:1px solid var(--border-strong,#4b4742);border-radius:12px";
  const h = document.createElement("h1");
  h.textContent = "Longhaul could not start";
  h.style.cssText = "margin:0 0 8px;font-size:16px";
  const p = document.createElement("p");
  p.textContent = "Something failed while the window was opening. Your files and runs are safe.";
  p.style.cssText = "margin:0 0 12px;color:var(--text-2,#c0bdb8)";
  const pre = document.createElement("pre");
  pre.textContent = msg;
  pre.style.cssText = "white-space:pre-wrap;margin:0 0 16px;padding:8px 12px;border-radius:5px;background:var(--bg-1,#12100e);font:12px var(--font-mono,monospace)";
  const b = document.createElement("button");
  b.textContent = "Reload";
  b.style.cssText = "height:28px;padding:0 12px;border-radius:5px;border:1px solid var(--border-strong,#4b4742);background:var(--bg-3,#22201d);color:inherit;cursor:pointer";
  b.onclick = () => location.reload();
  box.append(h, p, pre, b);
  target.append(box);
}

async function start() {
  try {
    // Dynamic imports: a module that fails to load (a dev server hiccup, a broken shared file) lands in the
    // catch below and shows the error page, instead of stopping this file before it runs (a white window).
    // The shell mounts at once; views load in parallel (the shell routes when they are in), so the first
    // paint does not wait for the heaviest view chunk.
    // Start fetching the view named in the URL right away, in parallel with the shell itself.
    const wanted = decodeURIComponent(location.hash.slice(1));
    if (wanted) void import("./lib/shell/registry").then((r) => r.loadView(wanted));
    const { default: App } = await import("./App.svelte");
    mount(App, { target: document.getElementById("app")! });
  } catch (e) {
    console.error(e);
    fatal(e);
  }
}

start();
