// Browser-only stand-in for the native child webview (the iframe fallback when not in Tauri). Like the real
// pane it is a separate layer placed at the bounds the view sends, above the DOM, shown and hidden by
// `browser_show`. The made up Tideline web app dev server (localhost:5173) is simulated with local pages, so the preview
// never touches the network. Other local ports fail like a stopped server; public sites load in a real frame,
// except well known ones that refuse framing. Scenarios: `error` (the pane cannot start).
// Registration is deferred to a microtask (see shell.ts for why).
import { emitMock, registerMock } from "../index";
import type { BrowserAction, BrowserNav, Bounds } from "../gen";
import { FRAME_REFUSED } from "../../../views/browser/browser.logic";
// The same page helper the real app injects: here it runs against the demo frame's document.
import PAGE_JS from "../../../../src-tauri/src/browser/page.js?raw";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";

// Recent sites for the start page (the view reads them from storage at mount).
try {
  if (scenario === "empty") localStorage.removeItem("longhaul.browser.recent");
  else if (!localStorage.getItem("longhaul.browser.recent")) {
    const at = Date.now();
    localStorage.setItem("longhaul.browser.recent", JSON.stringify([
      { url: "http://localhost:5173/today", title: "Today · tideline", at: at - 6 * 60e3 },
      { url: "http://localhost:5173/habits", title: "Habits · tideline", at: at - 25 * 60e3 },
      { url: "http://localhost:5173/weekly", title: "Weekly summary · tideline", at: at - 3 * 3600e3 },
    ]));
  }
} catch {
  /* storage blocked */
}

interface Pane {
  label: string;
  layer: HTMLDivElement;
  frame: HTMLIFrameElement;
  url: string;
  title: string | null;
  history: string[];
  index: number;
  visible: boolean;
  timer: ReturnType<typeof setTimeout> | null;
}
const panes = new Map<string, Pane>();

const REFUSES = /(^|\.)(google\.[a-z.]+|github\.com|duckduckgo\.com|stackoverflow\.com|x\.com|twitter\.com|facebook\.com|linkedin\.com|youtube\.com|bing\.com)$/i;

const CSS = `
  *{box-sizing:border-box} body{margin:0;font:15px/1.55 system-ui,"Segoe UI",sans-serif;color:#1f2328;background:#fbfaf7}
  header{display:flex;align-items:center;justify-content:space-between;padding:18px 32px;border-bottom:1px solid #e7e3db;background:#fff}
  .logo{font-weight:700;letter-spacing:-.01em;color:#1f2328;text-decoration:none;font-size:17px}
  nav a{margin-left:22px;color:#4b4f56;text-decoration:none} nav a:hover{color:#1f2328}
  .badge{display:inline-block;min-width:20px;padding:0 6px;margin-left:6px;border-radius:10px;background:#1f2328;color:#fff;font-size:12px;text-align:center}
  main{max-width:880px;margin:0 auto;padding:48px 32px}
  h1{font-size:34px;letter-spacing:-.02em;margin:0 0 10px} p.lead{color:#555b63;font-size:17px;margin:0 0 32px}
  .grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:16px}
  .card{background:#fff;border:1px solid #e7e3db;border-radius:10px;padding:16px}
  .swatch{height:110px;border-radius:7px;margin-bottom:12px}
  .price{color:#555b63} button,.btn{display:inline-block;margin-top:10px;padding:8px 14px;border:0;border-radius:7px;background:#1f2328;color:#fff;font:inherit;text-decoration:none;cursor:pointer}
  table{width:100%;border-collapse:collapse;background:#fff;border:1px solid #e7e3db;border-radius:10px;overflow:hidden}
  th,td{text-align:left;padding:12px 16px;border-bottom:1px solid #eeeae3} th{font-weight:600;background:#f6f4ef}
  .total{display:flex;justify-content:space-between;font-size:18px;font-weight:600;margin:20px 0}
  .cols{display:grid;grid-template-columns:1fr 240px;gap:24px;align-items:start}
  .who{color:#555b63;font-size:13px} .t{color:#555b63;font-variant-numeric:tabular-nums;text-align:right}
  .st{display:inline-flex;align-items:center;gap:6px;font-size:13px;font-weight:600;white-space:nowrap}
  .st::before{content:"";width:8px;height:8px;border-radius:50%;background:currentColor}
  .ok{color:#2f7a4a} .off{color:#9a6312} .held{color:#b4322b}
  .stat{display:flex;justify-content:space-between;padding:6px 0;color:#555b63} .stat b{color:#1f2328}
  @media (max-width:640px){.cols{grid-template-columns:1fr} main{padding:28px 18px} header{padding:14px 18px} nav a{margin-left:12px}}
`;

function shell(title: string, body: string, count = 3) {
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${title}</title><style>${CSS}</style></head><body>
  <header><a class="logo" href="/">tideline</a><nav><a href="/today">Today<span class="badge">${count}</span></a><a href="/habits">Habits</a><a href="/weekly">Weekly</a></nav></header>
  <main>${body}</main></body></html>`;
}

// Made up pages of the Tideline web app: no real people or data.
const ROW = (habit: string, cls: string, status: string, streak: string, time: string) =>
  `<tr><td><strong>${habit}</strong><div class="who">${streak}</div></td><td><span class="st ${cls}">${status}</span></td><td class="t">${time}</td></tr>`;
const TODAY = shell("Today · tideline", `<h1>Today</h1><p class="lead">Three habits today. Streaks count in your own local day.</p>
  <div class="cols"><table><tr><th>Habit</th><th>Status</th><th class="t">Reminder</th></tr>
    ${ROW("Drink water", "ok", "Done", "12 day streak", "08:00")}
    ${ROW("Walk after lunch", "off", "Rest day", "Rest day used this week", "13:00")}
    ${ROW("Read 10 pages", "held", "Due", "4 day streak", "21:00")}
  </table>
  <div class="card"><strong>This week</strong><div class="stat"><span>Check-ins</span><b>18</b></div><div class="stat"><span>Rest days</span><b>1</b></div><div class="stat"><span>Longest streak</span><b>12 days</b></div><a class="btn" href="/weekly">See the weekly summary</a></div></div>`);
const DEMO: Record<string, { title: string; html: string }> = {
  "/": { title: "Today · tideline", html: TODAY },
  "/today": { title: "Today · tideline", html: TODAY },
  "/habits": {
    title: "Habits · tideline",
    html: shell("Habits · tideline", `<h1>Habits</h1><p class="lead">Small things you do every day. Reminders never come between 22:00 and 07:00.</p>
      <table><tr><th>Habit</th><th>Status</th><th class="t">Reminder</th></tr>
        ${ROW("Drink water", "ok", "Active", "Every day, rest day Sunday", "08:00")}
        ${ROW("Read 10 pages", "ok", "Active", "Every day", "21:00")}
        ${ROW("Stretch", "off", "Paused", "Paused while travelling", "07:30")}
      </table>`),
  },
  "/weekly": {
    title: "Weekly summary · tideline",
    html: shell("Weekly summary · tideline", `<h1>Weekly summary</h1><p class="lead">Monday to Sunday, made up data.</p>
      <div class="grid"><div class="card"><strong>Check-ins</strong><div class="price">18</div></div><div class="card"><strong>Longest streak</strong><div class="price">12 days</div></div><div class="card"><strong>Rest days used</strong><div class="price">1</div></div></div>`),
  },
};

function fail(msg: string): never {
  throw new Error(msg);
}

function emit(p: Pane, loading: boolean) {
  const nav: BrowserNav = { label: p.label, url: p.url, title: p.title, loading };
  emitMock("browser://nav", nav);
}

function place(p: Pane, b: Bounds) {
  Object.assign(p.layer.style, { left: `${b.x}px`, top: `${b.y}px`, width: `${b.width}px`, height: `${b.height}px` });
}

/** Loads `url` into the pane. Throws like a failed navigation. */
function load(p: Pane, url: string, push: boolean) {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    fail(`That address is not valid: ${url}`);
  }
  const local = /^(localhost|127\.0\.0\.1|\[::1\])$/i.test(u.hostname);
  if (local && u.port !== "5173") fail(`Nothing is answering at ${u.host}. Start the dev server and try again.`);
  if (!local && REFUSES.test(u.hostname)) fail(FRAME_REFUSED);
  if (push) {
    p.history = [...p.history.slice(0, p.index + 1), url];
    p.index = p.history.length - 1;
  }
  p.url = url;
  p.title = null;
  if (p.timer) clearTimeout(p.timer);
  emit(p, true);
  const page = local ? DEMO[u.pathname.replace(/\/+$/, "") || "/"] : undefined;
  p.timer = setTimeout(() => {
    p.timer = null;
    if (local) {
      p.frame.removeAttribute("src");
      p.frame.srcdoc = page?.html ?? shell("Not found · tideline", `<h1>404</h1><p class="lead">There is no page at ${u.pathname}.</p>`);
      p.title = page?.title ?? "Not found · tideline";
    } else {
      p.frame.removeAttribute("srcdoc");
      p.frame.src = url;
      p.title = u.hostname;
    }
    emit(p, false);
  }, 280);
}

/** A stand-in picture (the browser build cannot photograph a frame): the page's own colours and headings
 *  drawn on a canvas, labelled as a demo. Base64 PNG without the data: prefix. */
function demoPicture(p: Pane, clip: Bounds | null): string {
  const doc = p.frame.contentDocument;
  const fw = p.frame.clientWidth || 800;
  const fh = p.frame.clientHeight || 500;
  const c = clip ?? { x: 0, y: 0, width: fw, height: fh };
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(Math.min(c.width, 1280)));
  canvas.height = Math.max(1, Math.round(c.height * (canvas.width / Math.max(1, c.width))));
  const g = canvas.getContext("2d");
  if (!g) return "";
  const k = canvas.width / Math.max(1, c.width);
  g.scale(k, k);
  g.translate(-c.x, -c.y);
  g.fillStyle = "#fbfaf7";
  g.fillRect(0, 0, fw, fh);
  // Draw the boxes and text of the visible elements: close enough to recognise the page.
  const els = doc ? Array.from(doc.body?.querySelectorAll("header, h1, p, th, td, .card, .btn, button, a, strong, .badge") ?? []) : [];
  for (const el of els) {
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.bottom < c.y || r.top > c.y + c.height) continue;
    const cs = p.frame.contentWindow?.getComputedStyle(el);
    const bg = cs?.backgroundColor ?? "";
    if (bg && bg !== "rgba(0, 0, 0, 0)") {
      g.fillStyle = bg;
      g.fillRect(r.left, r.top, r.width, r.height);
    }
    if (cs && (/^(H1|P|TH|TD|A|STRONG|BUTTON)$/.test(el.tagName) || el.classList.contains("btn") || el.classList.contains("badge"))) {
      g.fillStyle = cs.color;
      g.font = `${cs.fontWeight} ${cs.fontSize} system-ui, "Segoe UI", sans-serif`;
      g.textBaseline = "middle";
      const own = Array.from(el.childNodes).filter((n) => n.nodeType === 3).map((n) => n.nodeValue ?? "").join("").trim();
      if (own) g.fillText(own, r.left + parseFloat(cs.paddingLeft), r.top + r.height / 2, r.width);
    }
  }
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.fillStyle = "rgba(31,35,40,.72)";
  g.font = "600 11px system-ui, sans-serif";
  const tag = "Demo picture";
  const tw = g.measureText(tag).width + 12;
  g.fillRect(canvas.width - tw - 6, canvas.height - 22, tw, 16);
  g.fillStyle = "#fff";
  g.textBaseline = "middle";
  g.fillText(tag, canvas.width - tw, canvas.height - 14);
  return canvas.toDataURL("image/png").split(",")[1] ?? "";
}

function create(label: string, url: string, bounds: Bounds): Pane {
  const layer = document.createElement("div");
  layer.dataset.mockWebview = label;
  Object.assign(layer.style, { position: "fixed", zIndex: "40", background: "#fff", overflow: "hidden", display: "block" });
  const frame = document.createElement("iframe");
  frame.title = "Page preview";
  frame.setAttribute("sandbox", "allow-same-origin allow-forms");
  Object.assign(frame.style, { border: "0", width: "100%", height: "100%", display: "block" });
  layer.appendChild(frame);
  document.body.appendChild(layer);
  const p: Pane = { label, layer, frame, url, title: null, history: [], index: -1, visible: true, timer: null };
  // Links inside the simulated site navigate the pane, like they would in a real webview.
  frame.addEventListener("load", () => {
    try {
      frame.contentDocument?.addEventListener("click", (e) => {
        const a = (e.target as Element | null)?.closest?.("a");
        const href = a?.getAttribute("href");
        if (!href || !href.startsWith("/")) return;
        e.preventDefault();
        const next = new URL(href, p.url).toString();
        try {
          load(p, next, true);
        } catch {
          /* demo pages only link to each other */
        }
      });
    } catch {
      /* cross origin page */
    }
  });
  place(p, bounds);
  panes.set(label, p);
  return p;
}

function register() {
  registerMock("browser_open", (a) => {
    if (scenario === "error") fail("The browser pane could not start. WebView2 did not answer.");
    const label = String(a.label);
    const p = panes.get(label) ?? create(label, String(a.url), a.bounds as Bounds);
    place(p, a.bounds as Bounds);
    load(p, String(a.url), true);
  });
  registerMock("browser_set_bounds", (a) => {
    const p = panes.get(String(a.label));
    if (p) place(p, a.bounds as Bounds);
  });
  registerMock("browser_navigate", (a) => {
    const p = panes.get(String(a.label)) ?? fail("The browser pane is not open.");
    load(p, String(a.url), true);
  });
  registerMock("browser_action", (a) => {
    const p = panes.get(String(a.label)) ?? fail("The browser pane is not open.");
    const action = a.action as BrowserAction;
    if (action === "stop") {
      if (p.timer) clearTimeout(p.timer);
      p.timer = null;
      emit(p, false);
    } else if (action === "reload") load(p, p.url, false);
    else {
      const i = p.index + (action === "back" ? -1 : 1);
      if (i < 0 || i >= p.history.length) return;
      p.index = i;
      load(p, p.history[i], false);
    }
  });
  registerMock("browser_show", (a) => {
    const p = panes.get(String(a.label));
    if (!p) return;
    p.visible = Boolean(a.visible);
    p.layer.style.display = p.visible ? "block" : "none";
  });
  registerMock("browser_eval", () => undefined);
  registerMock("browser_page", (a) => {
    const p = panes.get(String(a.label)) ?? fail("The browser pane is not open.");
    const win = p.frame.contentWindow;
    const doc = p.frame.contentDocument;
    if (!win || !doc || !doc.body) fail("The page did not answer. It may still be loading.");
    const run = new Function("window", "document", "op", "args", `${PAGE_JS}\nreturn lhRun(op, args);`);
    return JSON.parse(JSON.stringify(run(win, doc, String(a.op), a.args ?? {}) ?? null));
  });
  registerMock("browser_capture", (a) => {
    const p = panes.get(String(a.label)) ?? fail("The browser pane is not open.");
    return demoPicture(p, a.clip as Bounds | null);
  });
  // Demo of "Claude uses this browser": turning the switch on shows one made up question a moment later.
  registerMock("browser_agent_set", (a) => {
    const on = Boolean(a.on);
    if (on) {
      const chat_key = String(a.chatKey);
      setTimeout(() => {
        emitMock("browser://agent-activity", { chat_key, tool: "browser_snapshot" });
        emitMock("browser://agent-ask", { id: `demo-${Date.now()}`, chat_key, site: "docs.example.com", url: "https://docs.example.com/pricing" });
      }, 900);
    }
    return on;
  });
  registerMock("browser_agent_answer", () => true);
  registerMock("browser_close", (a) => {
    const p = panes.get(String(a.label));
    if (!p) return;
    if (p.timer) clearTimeout(p.timer);
    p.layer.remove();
    panes.delete(p.label);
  });
}

queueMicrotask(register);
