"use strict";
// Owned by the scheduler team: config files store plain numbers as milliseconds.
const test = require("node:test");
const assert = require("node:assert/strict");
const { loadConfig } = require("../src/config.js");

test("defaults.json loads", () => {
  assert.deepEqual(loadConfig(), { timeoutMs: 1500, retryDelayMs: 250 });
});
