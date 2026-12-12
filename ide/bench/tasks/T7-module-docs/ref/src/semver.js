"use strict";
const NUM = /^(0|[1-9]\d*)$/;
const PART = /^[0-9A-Za-z-]+$/;
function parse(v) {
  if (typeof v !== "string") throw new TypeError("version must be a string");
  const m = /^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([^+]+))?(?:\+([0-9A-Za-z.-]+))?$/.exec(v.trim());
  if (!m) throw new TypeError(`invalid version: ${v}`);
  const prerelease = m[4] === undefined ? [] : m[4].split(".").map((p) => {
    if (!PART.test(p)) throw new TypeError(`invalid prerelease in ${v}`);
    if (/^\d+$/.test(p)) { if (!NUM.test(p)) throw new TypeError(`leading zero in ${v}`); return Number(p); }
    return p;
  });
  return { major: Number(m[1]), minor: Number(m[2]), patch: Number(m[3]), prerelease };
}
function format(o) {
  return `${o.major}.${o.minor}.${o.patch}${o.prerelease && o.prerelease.length ? "-" + o.prerelease.join(".") : ""}`;
}
const P = (v) => (typeof v === "string" ? parse(v) : v);
function cmpPre(a, b) {
  if (!a.length && !b.length) return 0;
  if (!a.length) return 1;
  if (!b.length) return -1;
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if (i >= a.length) return -1;
    if (i >= b.length) return 1;
    const x = a[i], y = b[i];
    if (x === y) continue;
    const xn = typeof x === "number", yn = typeof y === "number";
    if (xn && yn) return x < y ? -1 : 1;
    if (xn) return -1;
    if (yn) return 1;
    return x < y ? -1 : 1;
  }
  return 0;
}
function compare(a, b) {
  const x = P(a), y = P(b);
  for (const k of ["major", "minor", "patch"]) if (x[k] !== y[k]) return x[k] < y[k] ? -1 : 1;
  return cmpPre(x.prerelease, y.prerelease);
}
function expand(c) {
  const m = /^(\^|~|>=|<=|>|<|=)?\s*(.+)$/.exec(c);
  const op = m[1] || "=";
  const v = parse(m[2]);
  if (op === "^") {
    const hi = v.major > 0 ? { major: v.major + 1, minor: 0, patch: 0 } : v.minor > 0 ? { major: 0, minor: v.minor + 1, patch: 0 } : { major: 0, minor: 0, patch: v.patch + 1 };
    return [[">=", v], ["<", { ...hi, prerelease: [] }]];
  }
  if (op === "~") return [[">=", v], ["<", { major: v.major, minor: v.minor + 1, patch: 0, prerelease: [] }]];
  return [[op, v]];
}
function test(op, v, c) {
  const r = compare(v, c);
  return { "=": r === 0, ">": r > 0, ">=": r >= 0, "<": r < 0, "<=": r <= 0 }[op];
}
function satisfies(version, range) {
  const v = P(version);
  return String(range).split("||").some((set) => {
    const comps = set.trim().split(/\s+/).filter(Boolean).flatMap(expand);
    if (!comps.length) return false;
    if (!comps.every(([op, c]) => test(op, v, c))) return false;
    if (!v.prerelease.length) return true;
    return comps.some(([, c]) => c.prerelease.length && c.major === v.major && c.minor === v.minor && c.patch === v.patch);
  });
}
function maxSatisfying(versions, range) {
  let best = null;
  for (const v of versions) if (satisfies(v, range) && (best === null || compare(v, best) > 0)) best = v;
  return best;
}
module.exports = { parse, format, compare, satisfies, maxSatisfying };
