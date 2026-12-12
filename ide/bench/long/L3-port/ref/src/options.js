"use strict";
const DEFAULTS = Object.freeze({ delimiter: __DELIM__, depth: __DEPTH__, arrayLimit: __ARRAY_LIMIT__, allowDots: __ALLOW_DOTS__, arrayFormat: "indices" });
const CHECKS = {
  delimiter: (v) => typeof v === "string" && v.length > 0,
  depth: (v) => Number.isInteger(v) && v >= 0,
  arrayLimit: (v) => Number.isInteger(v) && v >= 0,
  allowDots: (v) => typeof v === "boolean",
  arrayFormat: (v) => v === "indices" || v === "brackets",
};
function resolveOptions(options = {}) {
  if (options === null || typeof options !== "object" || Array.isArray(options)) throw new TypeError("options must be an object");
  for (const [k, v] of Object.entries(options)) {
    if (!Object.prototype.hasOwnProperty.call(CHECKS, k)) throw new TypeError(`unknown option: ${k}`);
    if (!CHECKS[k](v)) throw new TypeError(`bad value for ${k}: ${JSON.stringify(v)}`);
  }
  return Object.freeze({ ...DEFAULTS, ...options });
}
module.exports = { DEFAULTS, resolveOptions };
