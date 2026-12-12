"use strict";
// Reads config/defaults.json. Timeouts in config files are written in milliseconds (the scheduler team's format).
const path = require("node:path");
const fs = require("node:fs");
const { parseDuration } = require("./duration.js");
function loadConfig(file = path.join(__dirname, "..", "config", "defaults.json")) {
  const raw = JSON.parse(fs.readFileSync(file, "utf8"));
  return { timeoutMs: parseDuration(raw.timeout), retryDelayMs: parseDuration(raw.retryDelay) };
}
module.exports = { loadConfig };
