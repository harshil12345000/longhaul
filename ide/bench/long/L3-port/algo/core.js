"use strict";
// Query string core: decoding and encoding with nested keys. Written for the legacy `qs-lite` module.

const BAD_KEYS = new Set(["__proto__", "constructor", "prototype"]);

function decodePart(s) {
  const t = s.replace(/\+/g, " ");
  try {
    return decodeURIComponent(t);
  } catch {
    return t;
  }
}

function encodePart(s) {
  return encodeURIComponent(s);
}

// "a[b][c]" -> ["a", "b", "c"]; brackets past `depth` stay as one literal last segment.
function splitKey(key, opts) {
  let k = key;
  if (opts.allowDots) k = k.replace(/\.([^.[\]]+)/g, "[$1]");
  const head = /^[^[]*/.exec(k)[0];
  if (!head) return [k];
  const segs = [head];
  let rest = k.slice(head.length);
  let depth = 0;
  while (rest && depth < opts.depth) {
    const m = /^\[([^[\]]*)\]/.exec(rest);
    if (!m) break;
    segs.push(m[1]);
    rest = rest.slice(m[0].length);
    depth++;
  }
  if (rest) segs.push(rest);
  return segs;
}

const isIndex = (s, opts) => /^(0|[1-9]\d*)$/.test(s) && Number(s) <= opts.arrayLimit;

function toObject(arr) {
  const o = {};
  arr.forEach((v, i) => {
    if (v !== undefined) o[i] = v;
  });
  return o;
}

function setLeaf(container, key, value) {
  if (Array.isArray(container) && key === "") {
    container.push(value);
    return;
  }
  const prev = container[key];
  if (prev === undefined) container[key] = value;
  else if (typeof prev === "string") container[key] = [prev, value];
  else if (Array.isArray(prev) && prev.every((x) => typeof x === "string")) prev.push(value);
  // a leaf that collides with an object is dropped
}

function assign(root, segs, value, opts) {
  if (segs.some((s) => BAD_KEYS.has(s))) return;
  let parent = null;
  let parentKey = null;
  let cur = root;
  for (let i = 0; i < segs.length; i++) {
    let k = segs[i];
    if (Array.isArray(cur) && k !== "" && !isIndex(k, opts)) {
      const o = toObject(cur);
      parent[parentKey] = o;
      cur = o;
    }
    if (i === segs.length - 1) {
      setLeaf(cur, k, value);
      return;
    }
    const next = segs[i + 1];
    const wantArray = next === "" || isIndex(next, opts);
    if (Array.isArray(cur) && k === "") k = String(cur.length);
    let child = cur[k];
    if (child === undefined) {
      child = wantArray ? [] : {};
      cur[k] = child;
    } else if (typeof child !== "object") return; // a scalar is already there: drop this pair
    parent = cur;
    parentKey = k;
    cur = child;
  }
}

function decodeQuery(input, opts) {
  const out = {};
  if (typeof input !== "string") return out;
  const s = input.startsWith("?") ? input.slice(1) : input;
  for (const part of s.split(opts.delimiter)) {
    if (!part) continue;
    const eq = part.indexOf("=");
    const rawKey = eq < 0 ? part : part.slice(0, eq);
    const rawVal = eq < 0 ? "" : part.slice(eq + 1);
    const key = decodePart(rawKey);
    if (!key) continue;
    assign(out, splitKey(key, opts), decodePart(rawVal), opts);
  }
  return out;
}

function encodeQuery(obj, opts) {
  const parts = [];
  const walk = (prefix, v) => {
    if (v === undefined || typeof v === "function") return;
    if (v === null) {
      parts.push(encodePart(prefix) + "=");
      return;
    }
    if (v instanceof Date) v = v.toISOString();
    if (Array.isArray(v)) {
      v.forEach((x, i) => walk(opts.arrayFormat === "brackets" ? prefix + "[]" : prefix + "[" + i + "]", x));
      return;
    }
    if (typeof v === "object") {
      for (const k of Object.keys(v)) walk(prefix + "[" + k + "]", v[k]);
      return;
    }
    parts.push(encodePart(prefix) + "=" + encodePart(String(v)));
  };
  if (obj && typeof obj === "object") for (const k of Object.keys(obj)) walk(k, obj[k]);
  return parts.join(opts.delimiter);
}

module.exports = { decodeQuery, encodeQuery, splitKey, decodePart, encodePart, BAD_KEYS };
