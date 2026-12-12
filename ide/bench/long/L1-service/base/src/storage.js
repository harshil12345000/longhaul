"use strict";
const fs = require("node:fs");
// A storage keeps the whole state: load() returns the saved state or null, save(state) replaces it.
function memoryStorage(initial = null) {
  let state = initial === null ? null : JSON.parse(JSON.stringify(initial));
  return {
    load: () => (state === null ? null : JSON.parse(JSON.stringify(state))),
    save: (s) => {
      state = JSON.parse(JSON.stringify(s));
    },
  };
}
function fileStorage(file) {
  return {
    load: () => (fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, "utf8")) : null),
    save: (s) => fs.writeFileSync(file, JSON.stringify(s, null, 2) + "\n"),
  };
}
module.exports = { memoryStorage, fileStorage };
