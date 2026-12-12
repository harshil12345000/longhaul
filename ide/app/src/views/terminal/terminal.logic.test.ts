import { test } from "node:test";
import assert from "node:assert/strict";
import { localUrls, byteLength, cleanTitle, debounce, exitWords, folderName, nextTitle, shellLabel, toBytes } from "./terminal.logic.ts";

test("nextTitle numbers duplicate shells", () => {
  assert.equal(nextTitle("pwsh", []), "pwsh");
  assert.equal(nextTitle("pwsh", ["pwsh"]), "pwsh 2");
  assert.equal(nextTitle("pwsh", ["pwsh", "pwsh 2"]), "pwsh 3");
  assert.equal(nextTitle("C:\\Windows\\System32\\cmd.exe", ["pwsh"]), "cmd");
});

test("shellLabel strips folders and extensions", () => {
  assert.equal(shellLabel(null), "pwsh");
  assert.equal(shellLabel("C:/Program Files/PowerShell/7/pwsh.exe"), "pwsh");
  assert.equal(shellLabel("bash"), "bash");
});

test("cleanTitle trims, caps and keeps the old name when empty", () => {
  assert.equal(cleanTitle("  dev   server ", "pwsh"), "dev server");
  assert.equal(cleanTitle("   ", "pwsh"), "pwsh");
  assert.equal(cleanTitle("x".repeat(60), "pwsh").length, 40);
});

test("exitWords", () => {
  assert.equal(exitWords(0), "Exited");
  assert.equal(exitWords(2), "Exited with code 2");
  assert.equal(exitWords(null), "Ended");
});

test("folderName", () => {
  assert.equal(folderName("C:/dev/demo-shop"), "demo-shop");
  assert.equal(folderName("C:\\dev\\demo-shop\\"), "demo-shop");
});

test("byteLength and toBytes accept every channel shape", () => {
  assert.equal(byteLength([1, 2, 3]), 3);
  assert.equal(byteLength(new Uint8Array(5)), 5);
  assert.equal(byteLength(new ArrayBuffer(7)), 7);
  assert.deepEqual([...toBytes([104, 105])], [104, 105]);
  assert.equal(toBytes(new ArrayBuffer(4)).length, 4);
});

test("debounce runs once after the last trigger", () => {
  const timers: Array<{ f: () => void; id: number }> = [];
  let id = 0;
  let runs = 0;
  const d = debounce(
    () => runs++,
    50,
    (f) => {
      timers.push({ f, id: ++id });
      return id;
    },
    (h) => {
      const i = timers.findIndex((t) => t.id === h);
      if (i >= 0) timers.splice(i, 1);
    },
  );
  d.trigger();
  d.trigger();
  d.trigger();
  assert.equal(timers.length, 1);
  timers[0].f();
  assert.equal(runs, 1);
  d.trigger();
  d.cancel();
  assert.equal(timers.length, 1); // the fired one stays in the fake list; the cancelled one is gone
});

test("localUrls finds dev servers in colored output", () => {
  assert.deepEqual(localUrls("  \x1b[32m➜\x1b[39m  Local:   \x1b[36mhttp://localhost:\x1b[1m5173\x1b[22m/\x1b[39m"), ["http://localhost:5173"]);
  assert.deepEqual(localUrls("ready on http://0.0.0.0:3000, and http://127.0.0.1:8080/api."), ["http://localhost:3000", "http://127.0.0.1:8080/api"]);
  assert.deepEqual(localUrls("see https://example.com"), []);
});
