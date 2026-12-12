"use strict";
// Reads config/defaults.json. Timeouts in config files are written in milliseconds (the scheduler team's format).
// parseDuration reads a bare number as seconds (README), so a bare number from a config file is marked as ms here.
const path = require("node:path");
const fs = require("node:fs");
const { parseDuration } = require("./duration.js");
const ms = (v) => (typeof v === "string" && /^\s*\d+(\.\d+)?\s*$/.test(v) ? v.trim() + "ms" : v);
function loadConfig(file = path.join(__dirname, "..", "config", "defaults.json")) {
  const raw = JSON.parse(fs.readFileSync(file, "utf8"));
  return { timeoutMs: parseDuration(ms(raw.timeout)), retryDelayMs: parseDuration(ms(raw.retryDelay)) };
}
module.exports = { loadConfig };
