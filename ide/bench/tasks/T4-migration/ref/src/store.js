"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { migrate } = require("./migrate.js");
const DEFAULT_FILE = path.join(__dirname, "..", "data", "users.json");
function loadStore(file = DEFAULT_FILE) {
  return migrate(JSON.parse(fs.readFileSync(file, "utf8")));
}
function saveStore(store, file = DEFAULT_FILE) {
  fs.writeFileSync(file, JSON.stringify(store, null, 2) + "\n");
}
module.exports = { loadStore, saveStore, DEFAULT_FILE };
