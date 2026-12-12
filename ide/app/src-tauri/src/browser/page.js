// Longhaul page helper. Runs INSIDE the page shown in the browser pane, never in the app window.
// Rust wraps it in a closure for every call (`page.rs`), so the page cannot replace these functions between
// calls; only small state (element refs, the console ring, the picker) lives on `window.__lhState`.
// Rules: use only `window` and `document` (the demo build runs this file against a same origin frame), no
// network, no storage. The pure helpers at the top are tested in node (views/browser/page.logic.test.ts).

var LH_MAX_SNAPSHOT = 20000;
var LH_MAX_SNIPPET = 1500;
var LH_MAX_TEXT = 20000;

// ---------------------------------------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------------------------------------

/** A bounded, inert copy of some HTML: no scripts, no inline event handlers, no javascript: links, no huge
 *  data: addresses, whitespace collapsed, at most `max` characters. */
function lhCleanSnippet(html, max) {
  var s = String(html == null ? "" : html);
  max = max || LH_MAX_SNIPPET;
  s = s.replace(/<script\b[\s\S]*?<\/script\s*>/gi, "");
  s = s.replace(/<script\b[^>]*>/gi, "");
  s = s.replace(/<style\b[\s\S]*?<\/style\s*>/gi, "");
  s = s.replace(/\s+on[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, "");
  s = s.replace(/\b(href|src|action|formaction|xlink:href)\s*=\s*("|')\s*javascript:[^"']*\2/gi, '$1="#"');
  s = s.replace(/\b(src|href)\s*=\s*("|')data:[^"']{64,}\2/gi, '$1="data:…"');
  s = s.replace(/\s+/g, " ").trim();
  if (s.length > max) s = s.slice(0, max - 1) + "…";
  return s;
}

function lhQuote(v) {
  return '"' + String(v).replace(/\\/g, "\\\\").replace(/"/g, '\\"') + '"';
}

function lhIdent(v) {
  var s = String(v);
  var out = "";
  for (var i = 0; i < s.length; i++) {
    var c = s.charAt(i);
    if (/[a-zA-Z0-9_-]/.test(c) && !(i === 0 && /[0-9]/.test(c))) out += c;
    else out += "\\" + (/[0-9]/.test(c) ? c.charCodeAt(0).toString(16) + " " : c);
  }
  return out;
}

/** Ids made by frameworks change between page loads: skip them. */
function lhStableId(id) {
  return !!id && id.length <= 64 && !/\d{4,}/.test(id) && !/^[0-9]/.test(id) && !/^(ember|react|radix|headlessui|mui|:r|svelte-)/i.test(id) && !/[:\s]/.test(id);
}

/** Readable class names only: no hashed or generated ones. */
function lhStableClass(c) {
  return /^[a-zA-Z][\w-]{0,40}$/.test(c) && !/\d{3,}/.test(c) && !/^(css|sc|jsx|svelte|emotion|tw)-/.test(c) && !/[A-Z].*[0-9]|[0-9].*[A-Z]/.test(c);
}

function lhAnchor(n) {
  if (n.testid) return "[data-testid=" + lhQuote(n.testid) + "]";
  if (lhStableId(n.id)) return "#" + lhIdent(n.id);
  return "";
}

function lhPart(n) {
  var classes = (n.classes || []).filter(lhStableClass).slice(0, 2);
  var s = n.tag + classes.map(function (c) { return "." + lhIdent(c); }).join("");
  if ((n.count || 1) > 1) s += ":nth-of-type(" + n.nth + ")";
  return s;
}

/** A stable CSS selector. `chain[0]` is the element, `chain[k]` its k-th ancestor, each
 *  `{tag, id, testid, classes, nth, count}` (nth and count among siblings of the same tag). Prefers the
 *  element's data-testid, then its id, then a short path anchored on the nearest testid or id. */
function lhBuildSelector(chain, isUnique) {
  var el = chain && chain[0];
  if (!el) return "";
  var own = lhAnchor(el);
  if (own && isUnique(own)) return own;
  var plain = lhPart({ tag: el.tag, classes: el.classes, count: 1 });
  if (isUnique(plain)) return plain;
  var sel = lhPart(el);
  if (isUnique(sel)) return sel;
  for (var k = 1; k < chain.length && k <= 6; k++) {
    var a = chain[k];
    var anchor = lhAnchor(a);
    if (anchor && isUnique(anchor + " " + sel)) return anchor + " " + sel;
    sel = lhPart(a) + " > " + sel;
    if (isUnique(sel)) return sel;
  }
  return sel;
}

/** The hover label: `button.primary.big · 120×32`. */
function lhLabel(n, w, h) {
  var classes = (n.classes || []).slice(0, 3).map(function (c) { return "." + c; }).join("");
  return n.tag + classes + " · " + Math.round(w) + "×" + Math.round(h);
}

// ---------------------------------------------------------------------------------------------------------
// Page state
// ---------------------------------------------------------------------------------------------------------

function lhState() {
  var s = window.__lhState;
  if (!s || s.v !== 1) {
    s = { v: 1, seq: 0, refs: new Map(), console: [], consoleOn: false, pick: null };
    try {
      Object.defineProperty(window, "__lhState", { value: s, configurable: true, enumerable: false, writable: true });
    } catch (e) {
      window.__lhState = s;
    }
  }
  return s;
}

function lhInstallConsole() {
  var s = lhState();
  if (s.consoleOn) return;
  s.consoleOn = true;
  function push(level, args) {
    try {
      var text = Array.prototype.map.call(args, function (a) {
        if (typeof a === "string") return a;
        try { return JSON.stringify(a); } catch (e) { return String(a); }
      }).join(" ");
      s.console.push({ level: level, text: text.slice(0, 500), at: Date.now() });
      if (s.console.length > 50) s.console.splice(0, s.console.length - 50);
    } catch (e) { /* never break the page */ }
  }
  ["log", "info", "warn", "error", "debug"].forEach(function (level) {
    var original = window.console[level];
    if (typeof original !== "function") return;
    window.console[level] = function () {
      push(level, arguments);
      return original.apply(this, arguments);
    };
  });
  window.addEventListener("error", function (e) { push("error", ["Page error: " + (e && e.message ? e.message : "unknown")]); });
  window.addEventListener("unhandledrejection", function (e) {
    var r = e && e.reason;
    push("error", ["Unhandled promise rejection: " + (r && r.message ? r.message : String(r))]);
  });
}

function lhRef(el) {
  var s = lhState();
  if (!el.__lhRef) {
    s.seq += 1;
    var ref = "e" + s.seq;
    try {
      Object.defineProperty(el, "__lhRef", { value: ref, enumerable: false, configurable: true });
    } catch (e) {
      return "";
    }
    s.refs.set(ref, typeof WeakRef === "function" ? new WeakRef(el) : { deref: function () { return el; } });
  }
  return el.__lhRef;
}

function lhTarget(a) {
  var el = null;
  if (a.ref) {
    var w = lhState().refs.get(String(a.ref));
    el = w ? w.deref() : null;
    if (!el || !el.isConnected) throw new Error("No element has ref " + a.ref + " any more. Take a new snapshot.");
  } else if (a.selector) {
    try { el = document.querySelector(String(a.selector)); } catch (e) { throw new Error("That is not a valid CSS selector: " + a.selector); }
    if (!el) throw new Error("No element matches " + a.selector + ".");
  } else {
    throw new Error("Give a ref from the snapshot or a CSS selector.");
  }
  return el;
}

// ---------------------------------------------------------------------------------------------------------
// Reading the page
// ---------------------------------------------------------------------------------------------------------

var LH_ROLES = {
  A: "link", BUTTON: "button", SELECT: "combobox", TEXTAREA: "textbox", IMG: "img", NAV: "navigation", MAIN: "main",
  HEADER: "banner", FOOTER: "contentinfo", FORM: "form", LI: "listitem", UL: "list", OL: "list", TABLE: "table",
  TR: "row", TD: "cell", TH: "columnheader", LABEL: "label", DIALOG: "dialog", SUMMARY: "button", ASIDE: "complementary",
  H1: "heading", H2: "heading", H3: "heading", H4: "heading", H5: "heading", H6: "heading", OPTION: "option",
  SECTION: "region", ARTICLE: "article", VIDEO: "video", AUDIO: "audio", IFRAME: "frame", CANVAS: "canvas", SVG: "img",
};
var LH_INTERESTING = /^(link|button|combobox|textbox|img|navigation|main|banner|contentinfo|form|heading|dialog|checkbox|radio|tab|menuitem|option|switch|slider|searchbox|table|row|cell|columnheader|listitem|list|frame|video|audio|label|region|article|complementary)$/;

function lhRole(el) {
  var r = el.getAttribute && el.getAttribute("role");
  if (r) return r.split(" ")[0];
  var tag = el.tagName;
  if (tag === "A" && !el.hasAttribute("href")) return "";
  if (tag === "INPUT") {
    var t = (el.getAttribute("type") || "text").toLowerCase();
    if (t === "checkbox" || t === "radio") return t;
    if (t === "button" || t === "submit" || t === "reset" || t === "image") return "button";
    if (t === "range") return "slider";
    if (t === "search") return "searchbox";
    if (t === "hidden") return "";
    return "textbox";
  }
  return LH_ROLES[tag] || "";
}

function lhShort(text, max) {
  var s = String(text || "").replace(/\s+/g, " ").trim();
  return s.length > max ? s.slice(0, max - 1) + "…" : s;
}

function lhName(el) {
  var a = el.getAttribute("aria-label");
  if (a) return lhShort(a, 80);
  var by = el.getAttribute("aria-labelledby");
  if (by) {
    var parts = by.split(/\s+/).map(function (id) { var n = document.getElementById(id); return n ? n.textContent : ""; });
    var joined = lhShort(parts.join(" "), 80);
    if (joined) return joined;
  }
  if (el.id && /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName)) {
    try {
      var lab = document.querySelector("label[for=" + lhQuote(el.id) + "]");
      if (lab) return lhShort(lab.textContent, 80);
    } catch (e) { /* odd id */ }
  }
  var attr = el.getAttribute("alt") || el.getAttribute("title") || el.getAttribute("placeholder");
  if (attr) return lhShort(attr, 80);
  if (/^(A|BUTTON|SUMMARY|OPTION|LABEL|H[1-6]|TH|TD|LI)$/.test(el.tagName) || /button|link|tab|menuitem|option/.test(el.getAttribute("role") || "")) {
    return lhShort(el.innerText || el.textContent, 80);
  }
  return "";
}

function lhOwnText(el) {
  var s = "";
  for (var c = el.firstChild; c; c = c.nextSibling) if (c.nodeType === 3) s += c.nodeValue;
  return lhShort(s, 160);
}

function lhHidden(el) {
  if (el.hasAttribute("hidden") || el.getAttribute("aria-hidden") === "true") return true;
  var cs = window.getComputedStyle(el);
  if (cs.display === "none" || cs.visibility === "hidden") return true;
  if (el.getClientRects().length === 0 && cs.display !== "contents") return true;
  return false;
}

function lhSnapshot() {
  var lines = [];
  var size = 0;
  var cut = false;
  var vh = window.innerHeight;
  function emit(line) {
    if (cut) return;
    if (size + line.length + 1 > LH_MAX_SNAPSHOT) { cut = true; return; }
    lines.push(line);
    size += line.length + 1;
  }
  function walk(el, depth) {
    if (cut || el.nodeType !== 1) return;
    if (/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|HEAD|META|LINK)$/.test(el.tagName)) return;
    if (el.hasAttribute("data-longhaul-picker")) return;
    if (lhHidden(el)) return;
    var role = lhRole(el);
    var name = lhName(el);
    var own = lhOwnText(el);
    var show = LH_INTERESTING.test(role) || (!!own && own !== name);
    var next = depth;
    if (show) {
      var tag = role || "text";
      var line = new Array(depth + 1).join("  ") + "- " + tag;
      if (name) line += " " + lhQuote(name);
      if (own && own !== name) line += ": " + own;
      if (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT") {
        var t = (el.getAttribute("type") || "").toLowerCase();
        if (t === "checkbox" || t === "radio") line += el.checked ? " [checked]" : " [not checked]";
        else if (t === "password") line += el.value ? " [value hidden]" : "";
        else if (el.value) line += " [value=" + lhQuote(lhShort(el.value, 80)) + "]";
        if (el.disabled) line += " [disabled]";
      }
      if (role === "heading") line += " [level " + el.tagName.slice(1) + "]";
      if (role === "link") { var href = el.getAttribute("href") || ""; if (href && href.length < 120 && !/^javascript:/i.test(href)) line += " [to " + href + "]"; }
      var r = el.getBoundingClientRect();
      if (r.bottom < 0 || r.top > vh) line += " [off screen]";
      line += " [ref=" + lhRef(el) + "]";
      emit(line);
      next = depth + 1;
    }
    if (el.shadowRoot) for (var s = el.shadowRoot.firstElementChild; s; s = s.nextElementSibling) walk(s, next);
    for (var c = el.firstElementChild; c; c = c.nextElementSibling) walk(c, next);
  }
  if (document.body) walk(document.body, 0);
  var head = "Page: " + (document.title || "(no title)") + "\nAddress: " + window.location.href +
    "\nViewport: " + window.innerWidth + "×" + window.innerHeight + ", scrolled to " + Math.round(window.scrollY) +
    " of " + Math.round((document.documentElement || document.body).scrollHeight) + "\n";
  return head + lines.join("\n") + (cut ? "\n(cut at " + LH_MAX_SNAPSHOT + " characters: scroll or read a part with browser_read_text)" : "");
}

function lhDescribe(el) {
  var role = lhRole(el) || el.tagName.toLowerCase();
  var name = lhName(el);
  return role + (name ? " " + lhQuote(name) : "");
}

// ---------------------------------------------------------------------------------------------------------
// Acting on the page (synthetic events: isTrusted is false, a few sites ignore them)
// ---------------------------------------------------------------------------------------------------------

function lhClick(a) {
  var el = lhTarget(a);
  el.scrollIntoView({ block: "center", inline: "center" });
  if (el.focus) el.focus({ preventScroll: true });
  var r = el.getBoundingClientRect();
  var o = { bubbles: true, cancelable: true, view: window, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 0 };
  ["pointerdown", "mousedown", "pointerup", "mouseup"].forEach(function (t) {
    var E = t.indexOf("pointer") === 0 && window.PointerEvent ? window.PointerEvent : window.MouseEvent;
    el.dispatchEvent(new E(t, o));
  });
  el.click();
  return "Clicked " + lhDescribe(el) + ".";
}

function lhKey(a, target) {
  var el = target || document.activeElement || document.body;
  var key = String(a.key || "");
  if (!key) throw new Error("Name a key, for example Enter, Tab, Escape or ArrowDown.");
  var o = { key: key, code: key.length === 1 ? "Key" + key.toUpperCase() : key, bubbles: true, cancelable: true };
  var go = el.dispatchEvent(new window.KeyboardEvent("keydown", o));
  if (key.length === 1) el.dispatchEvent(new window.KeyboardEvent("keypress", o));
  el.dispatchEvent(new window.KeyboardEvent("keyup", o));
  if (go && key === "Enter") {
    var form = el.form || (el.closest ? el.closest("form") : null);
    if (form && el.tagName !== "TEXTAREA") {
      if (form.requestSubmit) form.requestSubmit(); else form.submit();
    } else if (el.tagName === "BUTTON" || el.tagName === "A") {
      el.click();
    }
  }
  return "Pressed " + key + " on " + lhDescribe(el) + ".";
}

function lhType(a) {
  var el = lhTarget(a);
  var text = String(a.text == null ? "" : a.text);
  el.scrollIntoView({ block: "center" });
  if (el.focus) el.focus();
  if (el.isContentEditable) {
    if (a.clear !== false) document.execCommand("selectAll", false);
    document.execCommand("insertText", false, text);
  } else if (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName)) {
    var proto = el.tagName === "TEXTAREA" ? window.HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? window.HTMLSelectElement.prototype : window.HTMLInputElement.prototype;
    var desc = Object.getOwnPropertyDescriptor(proto, "value");
    var next = a.clear === false ? (el.value || "") + text : text;
    if (desc && desc.set) desc.set.call(el, next); else el.value = next;
    el.dispatchEvent(new window.Event("input", { bubbles: true }));
    el.dispatchEvent(new window.Event("change", { bubbles: true }));
  } else {
    throw new Error(lhDescribe(el) + " is not a text field.");
  }
  var out = "Typed " + text.length + " characters into " + lhDescribe(el) + ".";
  if (a.submit) out += " " + lhKey({ key: "Enter" }, el);
  return out;
}

function lhScroll(a) {
  if (a.ref || a.selector) {
    var el = lhTarget(a);
    el.scrollIntoView({ block: "center" });
    return "Scrolled " + lhDescribe(el) + " into view.";
  }
  if (a.to === "top") window.scrollTo(0, 0);
  else if (a.to === "bottom") window.scrollTo(0, (document.documentElement || document.body).scrollHeight);
  else window.scrollBy(Number(a.dx) || 0, a.dy == null ? Math.round(window.innerHeight * 0.8) : Number(a.dy) || 0);
  return "Scrolled to " + Math.round(window.scrollY) + " of " + Math.round((document.documentElement || document.body).scrollHeight) + ".";
}

function lhReadText(a) {
  var el = a.ref || a.selector ? lhTarget(a) : document.body;
  var text = String((el && (el.innerText || el.textContent)) || "").replace(/\n{3,}/g, "\n\n").trim();
  return text.length > LH_MAX_TEXT ? text.slice(0, LH_MAX_TEXT) + "\n(cut at " + LH_MAX_TEXT + " characters)" : text;
}

function lhFind(a) {
  if (a.selector) {
    try {
      var el = document.querySelector(String(a.selector));
      return !!el && !lhHidden(el);
    } catch (e) {
      throw new Error("That is not a valid CSS selector: " + a.selector);
    }
  }
  if (a.text) return String((document.body && document.body.innerText) || "").indexOf(String(a.text)) >= 0;
  throw new Error("Give the text or a CSS selector to wait for.");
}

function lhViewport() {
  return {
    width: window.innerWidth, height: window.innerHeight, dpr: window.devicePixelRatio || 1,
    url: window.location.href, title: document.title, ready: document.readyState,
  };
}

function lhRect(a) {
  var r = lhTarget(a).getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

// ---------------------------------------------------------------------------------------------------------
// Picking an element to quote
// ---------------------------------------------------------------------------------------------------------

function lhNode(el) {
  var parent = el.parentElement;
  var same = parent ? Array.prototype.filter.call(parent.children, function (c) { return c.tagName === el.tagName; }) : [el];
  return {
    tag: el.tagName.toLowerCase(), id: el.id || "", testid: el.getAttribute("data-testid") || "",
    classes: Array.prototype.slice.call(el.classList || []), nth: same.indexOf(el) + 1, count: same.length,
  };
}

function lhChain(el) {
  var out = [];
  for (var n = el; n && n.nodeType === 1 && out.length < 8; n = n.parentElement) {
    out.push(lhNode(n));
    if (n.tagName === "BODY") break;
  }
  return out;
}

function lhSafeHtml(el) {
  var html = el.outerHTML || "";
  if (html.length > 40000) {
    var shallow = el.cloneNode(false);
    shallow.innerHTML = "…";
    el = shallow;
  } else {
    el = el.cloneNode(true);
  }
  var all = [el].concat(Array.prototype.slice.call(el.querySelectorAll ? el.querySelectorAll("*") : []));
  all.forEach(function (n) {
    if (n.tagName === "SCRIPT") { if (n.parentNode) n.parentNode.removeChild(n); return; }
    Array.prototype.slice.call(n.attributes || []).forEach(function (at) { if (/^on/i.test(at.name)) n.removeAttribute(at.name); });
  });
  return el.outerHTML;
}

function lhStyles(el) {
  var cs = window.getComputedStyle(el);
  return {
    color: cs.color, background: cs.backgroundColor, "font-size": cs.fontSize, "font-weight": cs.fontWeight,
    "font-family": (cs.fontFamily || "").split(",")[0].replace(/["']/g, "").trim(), padding: cs.padding, margin: cs.margin,
    "border-radius": cs.borderRadius, display: cs.display,
  };
}

function lhSelection(el) {
  var r = el.getBoundingClientRect();
  return {
    selector: lhBuildSelector(lhChain(el), function (sel) { try { return document.querySelectorAll(sel).length === 1; } catch (e) { return false; } }),
    tag: el.tagName.toLowerCase(), classes: Array.prototype.slice.call(el.classList || []).slice(0, 6),
    role: lhRole(el), name: lhName(el), text: lhShort(el.innerText || el.textContent, 160),
    rect: { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) },
    snippet: lhCleanSnippet(lhSafeHtml(el), LH_MAX_SNIPPET), styles: lhStyles(el),
    url: window.location.href, title: document.title,
  };
}

function lhPickStop(keep) {
  var s = lhState();
  if (s.pick && s.pick.cleanup) {
    s.pick.cleanup();
    s.pick.cleanup = null;
    s.pick.active = false;
  }
  if (!keep) s.pick = null;
  return { active: false };
}

function lhPickStart() {
  var s = lhState();
  lhPickStop(false);
  var host = document.createElement("div");
  host.setAttribute("data-longhaul-picker", "");
  host.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:2147483647;";
  var root = host.attachShadow ? host.attachShadow({ mode: "closed" }) : host;
  var box = document.createElement("div");
  box.style.cssText = "position:fixed;display:none;box-sizing:border-box;border:2px solid #b8892e;background:rgba(184,137,46,.14);border-radius:3px;pointer-events:none;";
  var tag = document.createElement("div");
  tag.style.cssText = "position:fixed;display:none;padding:3px 8px;border-radius:4px;background:#1d1f23;color:#f4efe4;font:12px/1.45 Consolas,ui-monospace,monospace;pointer-events:none;white-space:nowrap;max-width:70vw;overflow:hidden;text-overflow:ellipsis;box-shadow:0 2px 8px rgba(0,0,0,.25);";
  var tip = document.createElement("div");
  tip.textContent = "Click an element to quote it. Esc cancels.";
  tip.style.cssText = "position:fixed;top:10px;left:50%;transform:translateX(-50%);padding:6px 12px;border-radius:6px;background:#1d1f23;color:#f4efe4;font:13px/1.4 system-ui,'Segoe UI',sans-serif;pointer-events:none;box-shadow:0 2px 10px rgba(0,0,0,.3);";
  root.appendChild(box);
  root.appendChild(tag);
  root.appendChild(tip);
  (document.documentElement || document.body).appendChild(host);
  var current = null;
  function at(e) {
    // The event's own target first (a click made by a script has no position), then the point.
    var t = e.target;
    var el = t && t.nodeType === 1 && t !== host && t !== document.documentElement ? t : document.elementFromPoint(e.clientX, e.clientY);
    return el && el !== host && el.nodeType === 1 ? el : null;
  }
  function move(e) {
    var el = at(e);
    if (!el) return;
    current = el;
    var r = el.getBoundingClientRect();
    box.style.display = "block";
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    tag.textContent = lhLabel(lhNode(el), r.width, r.height);
    tag.style.display = "block";
    tag.style.left = Math.max(4, Math.min(r.left, window.innerWidth - 200)) + "px";
    tag.style.top = (r.top > 30 ? r.top - 26 : Math.min(r.bottom + 4, window.innerHeight - 26)) + "px";
  }
  function swallow(e) {
    e.preventDefault();
    e.stopPropagation();
    if (e.stopImmediatePropagation) e.stopImmediatePropagation();
  }
  function click(e) {
    swallow(e);
    var el = at(e) || current;
    if (!el) return;
    s.pick.result = lhSelection(el);
    lhPickStop(true);
  }
  function key(e) {
    if (e.key === "Escape") {
      swallow(e);
      s.pick.cancelled = true;
      lhPickStop(true);
    }
  }
  var swallowed = ["mousedown", "mouseup", "pointerdown", "pointerup", "auxclick", "dblclick", "contextmenu"];
  document.addEventListener("mousemove", move, true);
  document.addEventListener("click", click, true);
  document.addEventListener("keydown", key, true);
  swallowed.forEach(function (t) { document.addEventListener(t, swallow, true); });
  s.pick = {
    active: true, result: null, cancelled: false,
    cleanup: function () {
      document.removeEventListener("mousemove", move, true);
      document.removeEventListener("click", click, true);
      document.removeEventListener("keydown", key, true);
      swallowed.forEach(function (t) { document.removeEventListener(t, swallow, true); });
      if (host.parentNode) host.parentNode.removeChild(host);
    },
  };
  return { active: true };
}

function lhPickPoll() {
  var s = lhState();
  var p = s.pick;
  if (!p) return { active: false, result: null, cancelled: false };
  var out = { active: !!p.active, result: p.result, cancelled: !!p.cancelled };
  if (!p.active) s.pick = null;
  return out;
}

// ---------------------------------------------------------------------------------------------------------
// Entry
// ---------------------------------------------------------------------------------------------------------

function lhRun(op, a) {
  a = a || {};
  lhInstallConsole();
  switch (op) {
    case "snapshot": return lhSnapshot();
    case "click": return lhClick(a);
    case "type": return lhType(a);
    case "press_key": return lhKey(a);
    case "scroll": return lhScroll(a);
    case "read_text": return lhReadText(a);
    case "console": return lhState().console.slice(-50);
    case "find": return lhFind(a);
    case "viewport": return lhViewport();
    case "rect": return lhRect(a);
    case "pick_start": return lhPickStart();
    case "pick_poll": return lhPickPoll();
    case "pick_stop": return lhPickStop(false);
    default: throw new Error("Unknown page operation " + op);
  }
}
