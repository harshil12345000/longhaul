"use strict";
// qs-lite, the legacy query string module. Kept for old callers; new code uses src/ (see README).
const { decodeQuery, encodeQuery } = require("./core.js");

const DEFAULTS = { delimiter: __DELIM__, depth: __DEPTH__, arrayLimit: __ARRAY_LIMIT__, allowDots: __ALLOW_DOTS__, arrayFormat: "indices" };

function parse(str, opts) {
  return decodeQuery(str, Object.assign({}, DEFAULTS, opts));
}

function stringify(obj, opts) {
  return encodeQuery(obj, Object.assign({}, DEFAULTS, opts));
}

// Old callback style, still used by two scripts.
function parseAsync(str, opts, cb) {
  if (typeof opts === "function") {
    cb = opts;
    opts = undefined;
  }
  setImmediate(() => {
    try {
      cb(null, parse(str, opts));
    } catch (e) {
      cb(e);
    }
  });
}

module.exports = { parse, stringify, parseAsync, DEFAULTS };
