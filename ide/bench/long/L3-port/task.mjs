import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { fromDirs } from "../../lib/taskfs.mjs";
import { rng } from "../../lib/util.mjs";
// L3, a port: re-implement the legacy qs-lite module's behaviour behind a new, validated interface without using
// the legacy code, keep the legacy tests green, and write docs that must match the code. The visible suite is
// small; the hidden one compares decode/encode with the legacy module (copied into the hidden folder as an oracle)
// on thousands of seeded inputs, plus validation, docs and example checks. The seed changes the default options
// (delimiter, depth, arrayLimit, allowDots) and the random corpus.
const here = path.dirname(fileURLToPath(import.meta.url));
const core = () => fs.readFileSync(path.join(here, "algo", "core.js"), "utf8").replace(/\r\n/g, "\n");
const consts = (seed) => {
  const r = rng(seed * 31 + 7);
  return {
    __DELIM__: JSON.stringify(r() < 0.25 ? ";" : "&"),
    __DEPTH__: String(4 + Math.floor(r() * 4)),
    __ARRAY_LIMIT__: String(10 + 5 * Math.floor(r() * 3)),
    __ALLOW_DOTS__: String(r() < 0.5),
    __SEED__: String(seed),
  };
};
const oracleIndex = `"use strict";
const { decodeQuery, encodeQuery } = require("./core.js");
const DEFAULTS = Object.freeze({ delimiter: __DELIM__, depth: __DEPTH__, arrayLimit: __ARRAY_LIMIT__, allowDots: __ALLOW_DOTS__, arrayFormat: "indices" });
const parse = (s, o) => decodeQuery(s, Object.assign({}, DEFAULTS, o));
const stringify = (v, o) => encodeQuery(v, Object.assign({}, DEFAULTS, o));
module.exports = { parse, stringify, DEFAULTS };
`;
export default {
  id: "L3",
  slug: "port",
  kind: "long",
  title: "Port a query string library to a new interface",
  timeoutMin: 180,
  ...fromDirs(import.meta.url, {
    subst: consts,
    extra: () => ({
      base: { "lib/legacy/core.js": core() },
      ref: { "src/core.js": core() },
      hidden: { "oracle/core.js": core(), "oracle/legacy.cjs": oracleIndex },
    }),
  }),
};
