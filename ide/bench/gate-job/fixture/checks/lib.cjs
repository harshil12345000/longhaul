"use strict";
// Shared helper for the gate job checks: load a module from src/ or fail with a clear message.
const path = require("node:path");
exports.load = (name) => {
  try {
    return require(path.join(__dirname, "..", "src", name));
  } catch (e) {
    console.error(`cannot load src/${name}: ${e.message}`);
    process.exit(1);
  }
};
