"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
test("the package has a README", () => assert.ok(fs.existsSync(path.join(__dirname, "..", "README.md"))));
