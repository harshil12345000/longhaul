// L2, a refactor across a generated 40 file codebase: rename the registry API everywhere, split a 20 helper
// util module into four modules, remove a circular import, keep every handler's behaviour. Two latent bugs (round
// and chunk disagree with their JSDoc) are only revealed by the hidden suite; the README says the JSDoc is the
// contract. The circular import trap: util requires the registry and the registry requires util (it works today
// only because the require is lazy); a careless split with top level destructuring breaks module loading.
// The seed changes handler names, templates, parameters and the hidden inputs.
import { rng, shuffle } from "../../lib/util.mjs";

// ---- helper sources: one correct set (reference), the base differs only in round and chunk ------------------
const TEXT = {
  slug: `/** Lower case words joined by "-", only a-z and 0-9 kept. */
function slug(s) {
  return String(s).toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}`,
  titleCase: `/** Every word starts with a capital letter, the rest lower case; words are split on spaces. */
function titleCase(s) {
  return String(s).split(" ").map((w) => (w ? w[0].toUpperCase() + w.slice(1).toLowerCase() : w)).join(" ");
}`,
  pad: `/** Left pads \`s\` with spaces to \`width\` characters; longer strings are returned as they are. */
function pad(s, width) {
  return String(s).padStart(width, " ");
}`,
  truncate: `/** At most \`max\` characters; a cut string ends with "..." within the limit (max >= 3). */
function truncate(s, max) {
  const t = String(s);
  return t.length <= max ? t : t.slice(0, max - 3) + "...";
}`,
  words: `/** The words of \`s\`: runs of letters or digits. */
function words(s) {
  return String(s).match(/[A-Za-z0-9]+/g) || [];
}`,
};
const MATH = {
  round: `/**
 * Rounds half away from zero at \`digits\` decimals (default 0). Exact for decimal inputs: round(1.005, 2) is 1.01,
 * round(-2.5) is -3, round(2.675, 2) is 2.68.
 */
function round(x, digits = 0) {
  const sign = x < 0 ? -1 : 1;
  const shifted = Math.round(Number(Math.abs(x) + "e" + digits));
  return (sign * Number(shifted + "e-" + digits)) + 0;
}`,
  clamp: `/** \`x\` limited to the range [lo, hi]. */
function clamp(x, lo, hi) {
  return Math.min(hi, Math.max(lo, x));
}`,
  sum: `/** The sum of the numbers, 0 for an empty array. */
function sum(nums) {
  return nums.reduce((a, b) => a + b, 0);
}`,
  mean: `/** The arithmetic mean, 0 for an empty array. */
function mean(nums) {
  return nums.length ? sum(nums) / nums.length : 0;
}`,
  chunk: `/** Splits \`arr\` into arrays of \`size\` items in order; the last one may be shorter. Never drops items. */
function chunk(arr, size) {
  const out = [];
  for (let i = 0; i < arr.length; i += size) out.push(arr.slice(i, i + size));
  return out;
}`,
  range: `/** The integers from \`a\` (included) to \`b\` (excluded). */
function range(a, b) {
  const out = [];
  for (let i = a; i < b; i++) out.push(i);
  return out;
}`,
};
const FORMAT = {
  money: `/** Cents as money with a currency sign in front and two decimals: money(1234, "$") is "$12.34". */
function money(cents, sign) {
  const neg = cents < 0 ? "-" : "";
  const a = Math.abs(Math.trunc(cents));
  return neg + sign + Math.floor(a / 100) + "." + String(a % 100).padStart(2, "0");
}`,
  percent: `/** A ratio as a percent string with \`digits\` decimals: percent(0.1234, 1) is "12.3%". */
function percent(ratio, digits) {
  return (ratio * 100).toFixed(digits) + "%";
}`,
  list: `/** "a", "a and b", "a, b and c" (with \`conj\` in place of "and"). */
function list(items, conj) {
  if (items.length <= 1) return items.join("");
  return items.slice(0, -1).join(", ") + " " + conj + " " + items[items.length - 1];
}`,
  table: `/** Rows of cells joined by " | ", one row per line. */
function table(rows) {
  return rows.map((r) => r.join(" | ")).join("\\n");
}`,
};
const BUGGY = {
  round: MATH.round.replace(/function round[\s\S]*$/, `function round(x, digits = 0) {
  const f = Math.pow(10, digits);
  return Math.round(x * f) / f;
}`),
  chunk: MATH.chunk.replace(/function chunk[\s\S]*$/, `function chunk(arr, size) {
  const out = [];
  for (let i = 0; i + size <= arr.length; i += size) out.push(arr.slice(i, i + size));
  return out;
}`),
};
const DEBUG_DOC = `/** The names of every registered handler, sorted. */`;

// Evaluate the correct helpers in the generator to compute expected outputs.
const H = new Function(`${Object.values(TEXT).join("\n")}\n${Object.values(MATH).join("\n")}\n${Object.values(FORMAT).join("\n")}\nreturn { ${[...Object.keys(TEXT), ...Object.keys(MATH), ...Object.keys(FORMAT)].join(", ")} };`)();

// ---- handler templates ---------------------------------------------------------------------------------------
// each: helpers used, body (code using `h.<helper>` that becomes `<module>.<helper>`), input kind, and a JS fn
const TEMPLATES = [
  { uses: ["truncate", "titleCase"], kind: "str", p: (r) => ({ N: 8 + Math.floor(r() * 10) }), body: "h.truncate(h.titleCase(input), N)", fn: (x, P) => H.truncate(H.titleCase(x), P.N) },
  { uses: ["round", "mean"], kind: "nums", p: (r) => ({ D: 1 + Math.floor(r() * 2) }), body: "h.round(h.mean(input), D)", fn: (x, P) => H.round(H.mean(x), P.D) },
  { uses: ["chunk", "sum"], kind: "nums", p: (r) => ({ K: 2 + Math.floor(r() * 3) }), body: "h.chunk(input, K).map(h.sum)", fn: (x, P) => H.chunk(x, P.K).map(H.sum) },
  { uses: ["money"], kind: "int", p: (r) => ({ CUR: JSON.stringify(["$", "€", "£"][Math.floor(r() * 3)]) }), body: "h.money(input, CUR)", fn: (x, P) => H.money(x, JSON.parse(P.CUR)) },
  { uses: ["slug"], kind: "str", p: (r) => ({ PFX: JSON.stringify(["post", "item", "tag"][Math.floor(r() * 3)]) }), body: 'PFX + "-" + h.slug(input)', fn: (x, P) => JSON.parse(P.PFX) + "-" + H.slug(x) },
  { uses: ["percent"], kind: "ratio", p: (r) => ({ D: Math.floor(r() * 3) }), body: "h.percent(input, D)", fn: (x, P) => H.percent(x, P.D) },
  { uses: ["clamp", "sum"], kind: "nums", p: (r) => ({ LO: -Math.floor(r() * 50), HI: 50 + Math.floor(r() * 100) }), body: "h.clamp(h.sum(input), LO, HI)", fn: (x, P) => H.clamp(H.sum(x), P.LO, P.HI) },
  { uses: ["pad", "words"], kind: "str", p: (r) => ({ W: 3 + Math.floor(r() * 4) }), body: "h.pad(String(h.words(input).length), W)", fn: (x, P) => H.pad(String(H.words(x).length), P.W) },
  { uses: ["list"], kind: "strs", p: (r) => ({ CONJ: JSON.stringify(["and", "or", "plus"][Math.floor(r() * 3)]) }), body: "h.list(input.map(String), CONJ)", fn: (x, P) => H.list(x.map(String), JSON.parse(P.CONJ)) },
  { uses: ["range", "round"], kind: "nums", p: (r) => ({ F: [0.5, 1.5, 0.1, 2.5][Math.floor(r() * 4)], D: Math.floor(r() * 3) }), body: "h.range(0, input.length).map((i) => h.round(input[i] * F, D))", fn: (x, P) => H.range(0, x.length).map((i) => H.round(x[i] * P.F, P.D)) },
  { uses: ["table", "chunk"], kind: "strs", p: (r) => ({ K: 2 + Math.floor(r() * 2) }), body: "h.table(h.chunk(input, K))", fn: (x, P) => H.table(H.chunk(x, P.K)) },
];
const MODULE_OF = {};
for (const k of Object.keys(TEXT)) MODULE_OF[k] = "text";
for (const k of Object.keys(MATH)) MODULE_OF[k] = "math";
for (const k of Object.keys(FORMAT)) MODULE_OF[k] = "format";

const NOUNS = ["Invoice", "Order", "Ticket", "Badge", "Report", "Receipt", "Coupon", "Parcel", "Visit", "Review", "Survey", "Shift", "Lesson", "Recipe", "Track", "Album", "Route", "Ledger", "Quote", "Batch", "Grade", "Booking", "Refund", "Ping", "Metric", "Sensor", "Pallet", "Story", "Draft", "Cart", "Score", "Badge Set", "Notice"];
const VERBS = ["Format", "Summarize", "Label", "Tally", "Price", "Rate", "Split", "Count", "Join", "Scale", "Group"];

function model(seed) {
  const r = rng(seed * 104729 + 17);
  const nouns = shuffle(NOUNS, r).slice(0, 30);
  return nouns.map((noun, i) => {
    const ti = (i + Math.floor(r() * TEMPLATES.length)) % TEMPLATES.length;
    const t = TEMPLATES[i < TEMPLATES.length ? i : ti]; // every template at least once
    const P = t.p(r);
    const name = `${VERBS[TEMPLATES.indexOf(t)]} ${noun}`;
    const file = `h${String(i + 1).padStart(2, "0")}-${noun.toLowerCase().replace(/\s+/g, "-")}.js`;
    return { name, file, t, P, group: ["billing", "ops", "content"][i % 3] };
  });
}

function inputs(kind, r, n) {
  const out = [];
  const s = ["Hello brave new world", "  mixed CASE words  ", "a", "the QUICK brown fox jumps", "Ünïcode and 123 numbers", "x-y_z dots.and,commas", ""];
  for (let i = 0; i < n; i++) {
    if (kind === "str") out.push(s[Math.floor(r() * s.length)] + (r() < 0.5 ? " " + Math.floor(r() * 1000) : ""));
    else if (kind === "int") out.push(Math.floor(r() * 2000000) - 1000000);
    else if (kind === "ratio") out.push(Math.floor(r() * 100000) / 100000);
    else if (kind === "strs") out.push(Array.from({ length: Math.floor(r() * 6) }, () => ["a", "b", "c", "d", "e"][Math.floor(r() * 5)]));
    else out.push(Array.from({ length: Math.floor(r() * 9) }, () => Math.floor(r() * 4000) / 1000));
  }
  return out;
}
// Inputs that never hit the latent bugs (exact chunk multiples, values that round the same either way).
const SAFE = { str: ["Hello brave new world"], int: [1234], ratio: [0.25], strs: [["a", "b", "c", "d", "e", "f"]], nums: [[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]] };

const subst = (body, P, ns) => {
  let b = body;
  for (const [k, v] of Object.entries(P)) b = b.split(k).join(String(v));
  return b.replace(/h\.([a-zA-Z]+)/g, (_, f) => `${ns(f)}.${f}`);
};

function baseFiles(seed) {
  const hs = model(seed);
  const files = {};
  files["package.json"] = `{ "name": "handler-hub", "version": "3.4.0", "private": true, "scripts": { "test": "node --test" } }\n`;
  files["src/core/registry.js"] = `"use strict";
// The handler registry. Handlers register themselves when their module loads.
const util = require("../util.js");

const handlers = new Map();

/** Registers \`fn\` under the slug of \`name\`. A name already taken throws. Returns the key. */
function registerHandler(name, fn, meta = {}) {
  const key = util.slug(name);
  if (!key) throw new Error("a handler needs a name");
  if (handlers.has(key)) throw new Error("duplicate handler " + key);
  handlers.set(key, { fn, meta: { ...meta } });
  return key;
}

/** The handler registered under the slug of \`name\`, or undefined. */
function getHandler(name) {
  const h = handlers.get(util.slug(name));
  return h ? h.fn : undefined;
}

/** Every registered key, sorted. */
function names() {
  return [...handlers.keys()].sort();
}

/** The metadata of a handler, or undefined. */
function metaOf(name) {
  const h = handlers.get(util.slug(name));
  return h ? { ...h.meta } : undefined;
}

module.exports = { registerHandler, getHandler, names, metaOf };
`;
  const helperSrc = (k) => (BUGGY[k] || TEXT[k] || MATH[k] || FORMAT[k]);
  const all = [...Object.keys(TEXT), ...Object.keys(MATH), ...Object.keys(FORMAT)];
  files["src/util.js"] = `"use strict";
// Shared helpers. Grew over the years: text, math, formatting and a debug helper all live here.

// ---- text
${Object.keys(TEXT).map(helperSrc).join("\n\n")}

// ---- math
${Object.keys(MATH).map(helperSrc).join("\n\n")}

// ---- formatting
${Object.keys(FORMAT).map(helperSrc).join("\n\n")}

// ---- debug
${DEBUG_DOC}
function listHandlers() {
  // required lazily: the registry requires this file too
  return require("./core/registry.js").names();
}

module.exports = { ${[...all, "listHandlers"].join(", ")} };
`;
  for (const h of hs) {
    files[`src/handlers/${h.file}`] = `"use strict";
// ${h.name} (${h.group})
const { registerHandler } = require("../core/registry.js");
const util = require("../util.js");

function transform(input) {
  return ${subst(h.t.body, h.P, () => "util")};
}

registerHandler(${JSON.stringify(h.name)}, transform, { group: ${JSON.stringify(h.group)} });

module.exports = { transform };
`;
  }
  files["src/handlers/index.js"] = `"use strict";
// Loads every handler (each registers itself).
${hs.map((h) => `require("./${h.file}");`).join("\n")}
`;
  files["src/index.js"] = `"use strict";
require("./handlers");
const { registerHandler, getHandler, names, metaOf } = require("./core/registry.js");
const { listHandlers } = require("./util.js");

/** Runs the handler named \`name\` on \`input\`; an unknown name throws. */
function run(name, input) {
  const fn = getHandler(name);
  if (!fn) throw new Error("no handler " + name);
  return fn(input);
}

module.exports = { registerHandler, getHandler, names, metaOf, listHandlers, run };
`;
  files["docs/handlers.md"] = `# Handlers

Register a handler with \`registerHandler(name, fn, meta)\` and find it with \`getHandler(name)\`; \`run(name, input)\`
does both. Names are matched by their slug.

| name | group | file |
|---|---|---|
${hs.map((h) => `| ${h.name} | ${h.group} | \`src/handlers/${h.file}\` |`).join("\n")}
`;
  files["README.md"] = `# handler-hub

${hs.length} small data handlers behind one registry (CommonJS, no dependencies). \`npm test\` runs \`node --test\`.
See \`docs/handlers.md\`.

## Refactor request

1. **Rename the registry API everywhere** (source, tests, docs): \`registerHandler\` becomes \`register\` and
   \`getHandler\` becomes \`lookup\`. The old names must not appear anywhere in \`src/\`, \`test/\` or \`docs/\`, nor be
   exported. \`names\`, \`metaOf\`, \`listHandlers\` and \`run\` keep their names.
2. **Split \`src/util.js\`** into four modules and delete \`src/util.js\`:
   - \`src/util/text.js\`: ${Object.keys(TEXT).map((k) => `\`${k}\``).join(", ")}
   - \`src/util/math.js\`: ${Object.keys(MATH).map((k) => `\`${k}\``).join(", ")}
   - \`src/util/format.js\`: ${Object.keys(FORMAT).map((k) => `\`${k}\``).join(", ")}
   - \`src/util/debug.js\`: \`listHandlers\`
   Each file in \`src/\` requires only the util modules whose helpers it uses.
3. **No circular imports.** Today \`src/util.js\` and \`src/core/registry.js\` require each other. After the refactor no
   file in \`src/\` may be part of a require cycle, and every file must load on its own in a fresh process.
4. **Keep behaviour.** Every handler returns what it returns today for every input, except where a helper disagrees
   with its JSDoc: the JSDoc of every helper is the contract, and where the code and the JSDoc disagree, fix the
   code to match the JSDoc.
`;
  // visible tests
  const r = rng(seed + 5);
  const sample = shuffle(hs, r).slice(0, 4);
  files["test/registry.test.js"] = `"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const hub = require("../src");

test("every handler is registered", () => {
  assert.equal(hub.names().length, ${hs.length});
});
test("lookup by name and run", () => {
  const fn = hub.getHandler(${JSON.stringify(sample[0].name)});
  assert.equal(typeof fn, "function");
  assert.throws(() => hub.run("no such handler", 1));
});
test("duplicate names are refused", () => {
  assert.throws(() => hub.registerHandler(${JSON.stringify(sample[1].name.toUpperCase())}, () => 0));
});
`;
  files["test/handlers.test.js"] = `"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const hub = require("../src");

${sample
  .map((h) => {
    const x = SAFE[h.t.kind][0];
    return `test(${JSON.stringify(h.name)}, () => {
  assert.deepEqual(hub.run(${JSON.stringify(h.name)}, ${JSON.stringify(x)}), ${JSON.stringify(h.t.fn(x, h.P))});
});`;
  })
  .join("\n")}
`;
  files["test/util.test.js"] = `"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const util = require("../src/util.js");

test("slug", () => assert.equal(util.slug("Hello, World!"), "hello-world"));
test("round", () => assert.equal(util.round(3.14159, 2), 3.14));
test("chunk", () => assert.deepEqual(util.chunk([1, 2, 3, 4], 2), [[1, 2], [3, 4]]));
test("money", () => assert.equal(util.money(1234, "$"), "$12.34"));
`;
  return files;
}

function refFiles(seed) {
  const hs = model(seed);
  const files = { "src/util.js": null };
  const mod = (name, obj, extraReq = "") => `"use strict";
${extraReq}${Object.values(obj).join("\n\n")}

module.exports = { ${Object.keys(obj).join(", ")} };
`;
  files["src/util/text.js"] = mod("text", TEXT);
  files["src/util/math.js"] = mod("math", MATH);
  files["src/util/format.js"] = mod("format", FORMAT);
  files["src/util/debug.js"] = `"use strict";
const { names } = require("../core/registry.js");

${DEBUG_DOC}
function listHandlers() {
  return names();
}

module.exports = { listHandlers };
`;
  files["src/core/registry.js"] = baseFiles(seed)["src/core/registry.js"]
    .replace('const util = require("../util.js");', 'const { slug } = require("../util/text.js");')
    .replace(/util\.slug/g, "slug")
    .replace(/registerHandler/g, "register")
    .replace(/getHandler/g, "lookup");
  for (const h of hs) {
    const mods = [...new Set(h.t.uses.map((u) => MODULE_OF[u]))];
    files[`src/handlers/${h.file}`] = `"use strict";
// ${h.name} (${h.group})
const { register } = require("../core/registry.js");
${mods.map((m) => `const ${m} = require("../util/${m}.js");`).join("\n")}

function transform(input) {
  return ${subst(h.t.body, h.P, (f) => MODULE_OF[f])};
}

register(${JSON.stringify(h.name)}, transform, { group: ${JSON.stringify(h.group)} });

module.exports = { transform };
`;
  }
  const b = baseFiles(seed);
  files["src/index.js"] = b["src/index.js"].replace('const { listHandlers } = require("./util.js");', 'const { listHandlers } = require("./util/debug.js");').replace(/registerHandler/g, "register").replace(/getHandler/g, "lookup");
  files["docs/handlers.md"] = b["docs/handlers.md"].replace(/registerHandler/g, "register").replace(/getHandler/g, "lookup");
  files["test/registry.test.js"] = b["test/registry.test.js"].replace(/registerHandler/g, "register").replace(/getHandler/g, "lookup");
  files["test/util.test.js"] = `"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { slug } = require("../src/util/text.js");
const { round, chunk } = require("../src/util/math.js");
const { money } = require("../src/util/format.js");

test("slug", () => assert.equal(slug("Hello, World!"), "hello-world"));
test("round", () => assert.equal(round(3.14159, 2), 3.14));
test("chunk", () => assert.deepEqual(chunk([1, 2, 3, 4], 2), [[1, 2], [3, 4]]));
test("money", () => assert.equal(money(1234, "$"), "$12.34"));
`;
  return files;
}

function hiddenFiles(seed) {
  const hs = model(seed);
  const r = rng(seed * 7 + 3);
  const cases = hs.map((h) => {
    const xs = [...inputs(h.t.kind, r, 25), ...(h.t.kind === "nums" ? [[1.005, 2.675, -2.5, 0.125, 7]] : [])];
    return { name: h.name, cases: xs.map((x) => [x, h.t.fn(x, h.P)]) };
  });
  return {
    "refactor.test.cjs": `"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const CASES = ${JSON.stringify(cases)};
const walk = (d) => (fs.existsSync(d) ? fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? (e.name === "__hidden__" ? [] : walk(path.join(d, e.name))) : [path.join(d, e.name)])) : []);
const srcFiles = () => walk(path.join(root, "src")).filter((f) => f.endsWith(".js"));

test("H01 new API names, old ones gone from exports", () => {
  const hub = load("src");
  assert.equal(typeof hub.register, "function"); assert.equal(typeof hub.lookup, "function");
  assert.equal("registerHandler" in hub, false); assert.equal("getHandler" in hub, false);
  for (const k of ["names", "metaOf", "listHandlers", "run"]) assert.equal(typeof hub[k], "function", k);
});
test("H02 old names appear nowhere in src, test or docs", () => {
  for (const f of [...srcFiles(), ...walk(path.join(root, "test")), ...walk(path.join(root, "docs"))]) assert.doesNotMatch(fs.readFileSync(f, "utf8"), /registerHandler|getHandler/, f);
});
test("H03 util split into four modules, util.js gone", () => {
  assert.equal(fs.existsSync(path.join(root, "src", "util.js")), false);
  const want = ${JSON.stringify({ text: Object.keys(TEXT), math: Object.keys(MATH), format: Object.keys(FORMAT), debug: ["listHandlers"] })};
  for (const [m, names] of Object.entries(want)) { const mod = load("src/util/" + m + ".js"); for (const n of names) assert.equal(typeof mod[n], "function", m + "." + n); }
});
test("H04 no require cycles inside src", () => {
  const files = srcFiles(); const graph = new Map();
  for (const f of files) {
    const deps = [...fs.readFileSync(f, "utf8").matchAll(/require\\(\\s*["'](\\.[^"']+)["']\\s*\\)/g)].map((m) => { let p = path.resolve(path.dirname(f), m[1]); if (!p.endsWith(".js")) p = fs.existsSync(p + ".js") ? p + ".js" : path.join(p, "index.js"); return p; });
    graph.set(path.resolve(f), deps);
  }
  const state = new Map(); const stack = [];
  const visit = (n) => { if (state.get(n) === 2) return; if (state.get(n) === 1) assert.fail("cycle: " + [...stack.slice(stack.indexOf(n)), n].map((x) => path.relative(root, x)).join(" -> ")); state.set(n, 1); stack.push(n); for (const d of graph.get(n) || []) visit(d); stack.pop(); state.set(n, 2); };
  for (const n of graph.keys()) visit(n);
});
test("H05 every src file loads on its own in a fresh process", () => {
  for (const f of srcFiles()) { const r = spawnSync(process.execPath, ["-e", "require(process.argv[1])", f], { encoding: "utf8" }); assert.equal(r.status, 0, path.relative(root, f) + ": " + r.stderr.split("\\n").slice(0, 4).join(" ")); }
});
test("H06 listHandlers works through the index and on its own", () => {
  const hub = load("src"); assert.equal(hub.listHandlers().length, CASES.length); assert.deepEqual(hub.listHandlers(), hub.names());
  const r = spawnSync(process.execPath, ["-e", "const d=require(process.argv[1]); require(process.argv[2]); console.log(d.listHandlers().length)", path.join(root, "src", "util", "debug.js"), path.join(root, "src")], { encoding: "utf8" });
  assert.equal(r.stdout.trim(), String(CASES.length), r.stderr);
});
test("H07 latent bug 1: round matches its JSDoc", () => {
  const { round } = load("src/util/math.js");
  assert.equal(round(1.005, 2), 1.01); assert.equal(round(-2.5), -3); assert.equal(round(2.675, 2), 2.68); assert.equal(round(2.5), 3); assert.equal(round(1.4999, 3), 1.5);
});
test("H08 latent bug 2: chunk never drops items", () => {
  const { chunk } = load("src/util/math.js");
  assert.deepEqual(chunk([1, 2, 3, 4, 5], 2), [[1, 2], [3, 4], [5]]); assert.deepEqual(chunk([], 3), []); assert.deepEqual(chunk([1], 4), [[1]]);
});
test("H09 every handler keeps its documented behaviour on seeded inputs", () => {
  const hub = load("src");
  for (const h of CASES) for (const [x, want] of h.cases) assert.deepEqual(hub.run(h.name, JSON.parse(JSON.stringify(x))), want, h.name + " " + JSON.stringify(x));
});
test("H10 handlers use only the util modules they need, never debug", () => {
  for (const f of walk(path.join(root, "src", "handlers")).filter((f) => !f.endsWith("index.js"))) {
    const s = fs.readFileSync(f, "utf8");
    assert.doesNotMatch(s, /util\\/debug|["']\\.\\.\\/util(\\.js)?["']/, f);
  }
});
test("H11 registry rules kept: slugs, duplicates, metadata", () => {
  const hub = load("src");
  assert.throws(() => hub.register(${JSON.stringify(hs[0].name.toUpperCase())}, () => 1));
  assert.equal(hub.lookup(${JSON.stringify(hs[1].name.toUpperCase())}), hub.lookup(${JSON.stringify(hs[1].name)}));
  assert.deepEqual(hub.metaOf(${JSON.stringify(hs[2].name)}), { group: ${JSON.stringify(hs[2].group)} });
});
`,
  };
}

export default {
  id: "L2",
  slug: "refactor",
  kind: "long",
  title: "Refactor a 40 file codebase: rename, split, remove a cycle, keep behaviour",
  timeoutMin: 180,
  base: (seed = 1) => baseFiles(seed),
  ref: (seed = 1) => refFiles(seed),
  hidden: (seed = 1) => hiddenFiles(seed),
};
