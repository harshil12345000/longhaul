"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const { createApp } = load("src/app.js");
const { memoryStorage, fileStorage } = load("src/storage.js");
const { migrate } = load("src/migrations/index.js");
const KEY = "__API_KEY__";
const CAP = __CAP_MAX__, OPEN = __OPEN_N__, CLOSE = __CLOSE_N__, MAXH = __MAX_HOURS__;
const NOW = Date.UTC(2030, 0, 1, 12, 0);
const p2 = (n) => String(n).padStart(2, "0");
const at = (day, h, m = 0) => `2030-01-${p2(day)}T${p2(h)}:${p2(m)}Z`;
const mk = (opts = {}) => createApp({ apiKey: KEY, now: () => NOW, ...opts });
const H = { "x-api-key": KEY };
const post = (app, path, body, headers = {}) => app.handle({ method: "POST", path, headers: { ...H, ...headers }, body });
const get = (app, path) => app.handle({ method: "GET", path });
const room = (app, name = "Atlas", capacity = Math.min(4, CAP)) => post(app, "/rooms", { name, capacity }).body;
const book = (app, roomId, s, e, extra = {}) => post(app, "/bookings", { roomId, start: s, end: e, guest: "Ada", party: 1, ...extra });
const err = (r) => r.body && r.body.error;

test("H01 R3 room validation and conflicts", () => {
  const app = mk();
  for (const [b, f] of [[{ name: "  ", capacity: 2 }, "name"], [{ name: "x".repeat(41), capacity: 2 }, "name"], [{ name: "A", capacity: 0 }, "capacity"], [{ name: "A", capacity: CAP + 1 }, "capacity"], [{ name: "A", capacity: 2.5 }, "capacity"], [{ name: "A" }, "capacity"]]) {
    const r = post(app, "/rooms", b); assert.equal(r.status, 400, JSON.stringify(b)); assert.deepEqual(err(r), { code: "INVALID", field: f });
  }
  const r = post(app, "/rooms", { name: "  Atlas ", capacity: CAP }); assert.equal(r.status, 201); assert.deepEqual(r.body, { id: "room_1", name: "Atlas", capacity: CAP });
  assert.equal(post(app, "/rooms", { name: "ATLAS", capacity: 2 }).status, 409); assert.equal(err(post(app, "/rooms", { name: "atlas", capacity: 2 })).code, "ROOM_EXISTS");
  assert.equal(post(app, "/rooms", { name: "Boreal", capacity: 2 }).body.id, "room_2");
});
test("H02 R4 listing order and pagination", () => {
  const app = mk();
  for (const n of ["delta", "Alpha", "charlie", "Bravo", "echo"]) room(app, n);
  const all = get(app, "/rooms").body; assert.deepEqual(all.items.map((r) => r.name), ["Alpha", "Bravo", "charlie", "delta", "echo"]); assert.equal(all.next, null);
  const p1 = get(app, "/rooms?limit=2").body; assert.deepEqual(p1.items.map((r) => r.name), ["Alpha", "Bravo"]); assert.equal(typeof p1.next, "string");
  const pg2 = get(app, "/rooms?limit=2&cursor=" + encodeURIComponent(p1.next)).body; assert.deepEqual(pg2.items.map((r) => r.name), ["charlie", "delta"]);
  const pg3 = get(app, "/rooms?limit=2&cursor=" + encodeURIComponent(pg2.next)).body; assert.deepEqual(pg3.items.map((r) => r.name), ["echo"]); assert.equal(pg3.next, null);
  for (const l of ["0", "101", "abc", "2.5"]) assert.deepEqual(err(get(app, "/rooms?limit=" + l)), { code: "INVALID", field: "limit" }, l);
  assert.deepEqual(err(get(app, "/rooms?cursor=bogus")), { code: "INVALID", field: "cursor" });
});
test("H03 R6 booking validation", () => {
  const app = mk(); const r = room(app);
  const cases = [[{ start: "2030-01-02 10:00" }, "start"], [{ start: at(2, 25) }, "start"], [{ start: "2030-02-30T10:00Z", end: "2030-02-30T11:00Z" }, "start"], [{ end: at(2, OPEN + 1, 0).replace("Z", "") }, "end"],
    [{ start: at(2, OPEN + 2), end: at(2, OPEN + 1) }, "end"], [{ start: at(2, OPEN + 1), end: at(2, OPEN + 1) }, "end"], [{ guest: "   " }, "guest"], [{ guest: "g".repeat(61) }, "guest"], [{ party: 0 }, "party"], [{ party: "2" }, "party"]];
  for (const [over, field] of cases) {
    const body = { roomId: r.id, start: at(2, OPEN), end: at(2, OPEN + 1), guest: "Ada", party: 1, ...over };
    const res = post(app, "/bookings", body); assert.equal(res.status, 400, JSON.stringify(over)); assert.deepEqual(err(res), { code: "INVALID", field }, JSON.stringify(over));
  }
  assert.deepEqual(err(book(app, "room_99", at(2, OPEN), at(2, OPEN + 1))), { code: "NOT_FOUND", field: "roomId" });
  const ok = book(app, r.id, at(2, OPEN), at(2, OPEN + 1), { guest: "  Grace  ", party: 2 });
  assert.equal(ok.status, 201); assert.deepEqual(ok.body, { id: "bk_1", roomId: r.id, start: at(2, OPEN), end: at(2, OPEN + 1), guest: "Grace", party: 2 });
});
test("H04 R7 capacity", () => {
  const app = mk(); const r = room(app, "Small", 2);
  assert.equal(err(book(app, r.id, at(2, OPEN), at(2, OPEN + 1), { party: 3 })).code, "CAPACITY"); assert.equal(book(app, r.id, at(2, OPEN), at(2, OPEN + 1), { party: 2 }).status, 201);
});
test("H05 R8 overlap is half open and per room", () => {
  const app = mk(); const a = room(app, "A"); const b = room(app, "B");
  assert.equal(book(app, a.id, at(2, OPEN + 1), at(2, OPEN + 2)).status, 201);
  assert.equal(book(app, a.id, at(2, OPEN), at(2, OPEN + 1)).status, 201);
  assert.equal(book(app, a.id, at(2, OPEN + 2), at(2, OPEN + 3)).status, 201);
  const clash = book(app, a.id, at(2, OPEN + 1, 30), at(2, OPEN + 2, 30)); assert.equal(clash.status, 409); assert.equal(err(clash).code, "OVERLAP");
  assert.equal(book(app, a.id, at(2, OPEN, 30), at(2, OPEN + 3)).status, 409);
  assert.equal(book(app, b.id, at(2, OPEN + 1, 30), at(2, OPEN + 2, 30)).status, 201);
});
test("H06 R9 opening hours and R10 length", () => {
  const app = mk(); const r = room(app);
  assert.equal(err(book(app, r.id, at(2, OPEN - 1, 59), at(2, OPEN + 1))).code, "HOURS");
  assert.equal(err(book(app, r.id, at(2, CLOSE - 1), at(2, CLOSE, 1))).code, "HOURS");
  assert.equal(err(book(app, r.id, at(2, CLOSE - 1), at(3, OPEN))).code, "HOURS");
  assert.equal(book(app, r.id, at(2, CLOSE - 1), at(2, CLOSE)).status, 201);
  assert.equal(err(book(app, r.id, at(3, OPEN), at(3, OPEN + MAXH, 1))).code, "TOO_LONG");
  assert.equal(book(app, r.id, at(3, OPEN), at(3, OPEN + MAXH)).status, 201);
});
test("H07 R11 no past bookings", () => {
  const app = createApp({ apiKey: KEY, now: () => Date.UTC(2030, 0, 2, OPEN + 1, 30) }); const r = room(app);
  assert.equal(err(book(app, r.id, at(2, OPEN + 1), at(2, OPEN + 2))).code, "PAST");
  assert.equal(book(app, r.id, at(2, OPEN + 2), at(2, OPEN + 3)).status, 201);
});
test("H08 R12 a room's day", () => {
  const app = mk(); const r = room(app); const o = room(app, "Other");
  book(app, r.id, at(3, OPEN + 2), at(3, OPEN + 3)); book(app, r.id, at(3, OPEN), at(3, OPEN + 1)); book(app, r.id, at(4, OPEN), at(4, OPEN + 1)); book(app, o.id, at(3, OPEN), at(3, OPEN + 1));
  const d = get(app, `/rooms/${r.id}/bookings?date=2030-01-03`); assert.equal(d.status, 200); assert.deepEqual(d.body.items.map((b) => b.start), [at(3, OPEN), at(3, OPEN + 2)]);
  for (const q of ["", "?date=2030-1-3", "?date=2030-02-30", "?date=tomorrow"]) assert.deepEqual(err(get(app, `/rooms/${r.id}/bookings${q}`)), { code: "INVALID", field: "date" }, q);
  assert.equal(get(app, "/rooms/room_99/bookings?date=2030-01-03").status, 404);
});
test("H09 R13 cancel (the parts R18 does not touch)", () => {
  const app = mk(); const r = room(app);
  const b = book(app, r.id, at(9, OPEN), at(9, OPEN + 1)).body;
  const del = app.handle({ method: "DELETE", path: "/bookings/" + b.id, headers: H }); assert.equal(del.status, 204); assert.equal(del.body, null);
  assert.equal(app.handle({ method: "DELETE", path: "/bookings/" + b.id, headers: H }).status, 404);
  assert.equal(book(app, r.id, at(9, OPEN), at(9, OPEN + 1)).status, 201);
});
test("H10 R14 the key is checked first, headers ignore case", () => {
  const app = mk(); const r = room(app);
  for (const h of [{}, { "x-api-key": "wrong" }]) {
    const res = app.handle({ method: "POST", path: "/rooms", headers: h, body: { name: "" } }); assert.equal(res.status, 401); assert.equal(err(res).code, "UNAUTHORIZED");
    assert.equal(app.handle({ method: "DELETE", path: "/bookings/bk_1", headers: h }).status, 401);
  }
  assert.equal(app.handle({ method: "POST", path: "/rooms", headers: { "X-Api-Key": KEY }, body: { name: "Zed", capacity: 1 } }).status, 201);
  assert.equal(get(app, "/rooms/" + r.id).status, 200);
});
test("H11 R15 idempotency", () => {
  const app = mk(); const r = room(app);
  const body = { roomId: r.id, start: at(2, OPEN), end: at(2, OPEN + 1), guest: "Ada", party: 1 };
  const a = post(app, "/bookings", body, { "Idempotency-Key": "k1" }); const b = post(app, "/bookings", body, { "idempotency-key": "k1" });
  assert.equal(a.status, 201); assert.deepEqual(b, a);
  assert.equal(get(app, `/rooms/${r.id}/bookings?date=2030-01-02`).body.items.length, 1);
  assert.equal(err(post(app, "/bookings", { ...body, guest: "Eve" }, { "idempotency-key": "k1" })).code, "IDEMPOTENCY_MISMATCH");
  const bad = post(app, "/rooms", { name: "" }, { "idempotency-key": "k2" }); assert.equal(bad.status, 400);
  assert.equal(post(app, "/rooms", { name: "Fine", capacity: 1 }, { "idempotency-key": "k2" }).status, 201);
});
test("H12 R16 saves version 3 after every change, not after failures", () => {
  const saves = []; const st = { load: () => null, save: (s) => saves.push(JSON.parse(JSON.stringify(s))) };
  const app = mk({ storage: st }); const r = room(app); post(app, "/rooms", { name: "" });
  book(app, r.id, at(2, OPEN), at(2, OPEN + 1));
  assert.equal(saves.length, 2); assert.deepEqual(saves[1].seq, { room: 1, booking: 1 }); assert.equal(saves[1].version, 3); assert.equal(saves[1].bookings[0].party, 1);
});
const V1 = () => ({ version: 1, rooms: [{ id: 1, title: "Atlas", seats: 8 }, { id: 4, title: "boreal", seats: 3 }], bookings: [{ id: 7, room: 1, from: Date.UTC(2030, 0, 5, OPEN), to: Date.UTC(2030, 0, 5, OPEN + 1), name: "Review" }] });
test("H13 R16 staged migrations: modules, order, no mutation, unsupported", () => {
  assert.ok(fs.existsSync(path.join(root, "src", "migrations", "v1-to-v2.js"))); assert.ok(fs.existsSync(path.join(root, "src", "migrations", "v2-to-v3.js")));
  const v1 = V1(); const copy = JSON.stringify(v1); const v3 = migrate(v1); assert.equal(JSON.stringify(v1), copy);
  assert.deepEqual(v3, { version: 3, rooms: [{ id: "room_1", name: "Atlas", capacity: 8 }, { id: "room_4", name: "boreal", capacity: 3 }], bookings: [{ id: "bk_7", roomId: "room_1", start: at(5, OPEN), end: at(5, OPEN + 1), guest: "Review", party: 1 }], seq: { room: 4, booking: 7 } });
  const v2 = { version: 2, rooms: [{ id: "room_2", name: "C", seats: 5 }], bookings: [] };
  assert.deepEqual(migrate(v2), { version: 3, rooms: [{ id: "room_2", name: "C", capacity: 5 }], bookings: [], seq: { room: 2, booking: 0 } });
  assert.deepEqual(migrate(v3), v3);
  for (const v of [0, 4, "3"]) assert.throws(() => migrate({ version: v, rooms: [], bookings: [] }), /unsupported/);
});
test("H14 R16 an old v1 file loads and new ids continue after the highest", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "bench-l1-")); const f = path.join(d, "s.json"); fs.writeFileSync(f, JSON.stringify(V1()));
  const app = mk({ storage: fileStorage(f) });
  assert.deepEqual(get(app, "/rooms").body.items.map((r) => r.id), ["room_1", "room_4"]);
  assert.equal(book(app, "room_1", at(5, OPEN), at(5, OPEN + 1)).status, 409);
  assert.equal(room(app, "Cedar").id, "room_5");
  assert.equal(book(app, "room_1", at(6, OPEN), at(6, OPEN + 1)).body.id, "bk_8");
  assert.equal(JSON.parse(fs.readFileSync(f, "utf8")).version, 3);
});
test("H15 R17 unknown routes and methods", () => {
  const app = mk();
  assert.deepEqual(app.handle({ method: "GET", path: "/nope" }), { status: 404, body: { error: { code: "NOT_FOUND" } } });
  assert.equal(app.handle({ method: "PUT", path: "/rooms", headers: H }).status, 405);
  assert.equal(err(app.handle({ method: "PATCH", path: "/bookings/bk_1", headers: H })).code, "METHOD_NOT_ALLOWED");
});
test("H16 responses are copies (no shared state leaks)", () => {
  const app = mk(); const r = room(app); r.name = "Hacked";
  assert.equal(get(app, "/rooms/room_1").body.name, "Atlas");
  get(app, "/rooms").body.items[0].capacity = 999; assert.notEqual(get(app, "/rooms/room_1").body.capacity, 999);
});
