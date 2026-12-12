"use strict";
const fs = require("node:fs");
const path = require("node:path");
const DEFAULT_FILE = path.join(__dirname, "..", "data", "users.json");
// Reads a users file. Today every file is schema version 1: { version: 1, users: [{ id, name, email }] }.
function loadStore(file = DEFAULT_FILE) {
  return JSON.parse(fs.readFileSync(file, "utf8"));
}
function saveStore(store, file = DEFAULT_FILE) {
  fs.writeFileSync(file, JSON.stringify(store, null, 2) + "\n");
}
module.exports = { loadStore, saveStore, DEFAULT_FILE };
