"use strict";
const { v1ToV2 } = require("./v1-to-v2.js");
const { v2ToV3 } = require("./v2-to-v3.js");
const STEPS = { 1: v1ToV2, 2: v2ToV3 };
function migrate(data) {
  if (!data || typeof data !== "object") throw new Error("unsupported data");
  let d = JSON.parse(JSON.stringify(data));
  if (![1, 2, 3].includes(d.version)) throw new Error(`unsupported version ${d.version}`);
  while (d.version !== 3) d = STEPS[d.version](d);
  return d;
}
module.exports = { migrate, STEPS };
