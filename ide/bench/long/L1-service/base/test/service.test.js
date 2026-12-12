"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { createApp } = require("../src/app.js");
const KEY = "__API_KEY__";
const mk = () => createApp({ apiKey: KEY, now: () => Date.UTC(2030, 0, 1) });
const post = (app, path, body) => app.handle({ method: "POST", path, headers: { "x-api-key": KEY }, body });

test("create and get a room", () => {
  const app = mk();
  const r = post(app, "/rooms", { name: "Atlas", capacity: 4 });
  assert.equal(r.status, 201);
  assert.deepEqual(app.handle({ method: "GET", path: "/rooms/" + r.body.id }).body, r.body);
});
test("unknown room", () => {
  assert.equal(mk().handle({ method: "GET", path: "/rooms/room_99" }).status, 404);
});
test("posting needs the key", () => {
  assert.equal(mk().handle({ method: "POST", path: "/rooms", body: { name: "A", capacity: 2 } }).status, 401);
});
test("book a room", () => {
  const app = mk();
  const room = post(app, "/rooms", { name: "Atlas", capacity: 4 }).body;
  const b = post(app, "/bookings", { roomId: room.id, start: "2030-01-02T__OPEN__:00Z", end: "2030-01-02T__OPEN1__:00Z", guest: "Ada", party: 2 });
  assert.equal(b.status, 201);
  assert.equal(b.body.id, "bk_1");
});
