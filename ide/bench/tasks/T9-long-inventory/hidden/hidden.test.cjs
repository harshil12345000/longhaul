"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const root = path.resolve(__dirname, "..", "..");
const load = (p) => { try { return require(path.join(root, p)); } catch { return {}; } };
const money = load("src/money.js");
const sku = load("src/sku.js");
const { Inventory } = load("src/inventory.js");
const csv = load("src/csv.js");
const report = load("src/report.js");
const snap = load("src/snapshot.js");
const code = (c) => (e) => e && e.code === c;
const clock = () => { let t = 1000; const f = () => t; f.tick = (d) => { t += d; }; return f; };
const mk = (now) => {
  const inv = new Inventory({ now });
  inv.addItem({ sku: "ABC-0002", name: "Nut", priceCents: 5, qty: 50 });
  inv.addItem({ sku: "abc-0001", name: "Bolt", priceCents: 25, qty: 10 });
  return inv;
};
const tmp = (name, text) => { const d = fs.mkdtempSync(path.join(os.tmpdir(), "bench-t9-")); const f = path.join(d, name); fs.writeFileSync(f, text); return f; };
const cli = (...a) => spawnSync(process.execPath, [path.join(root, "bin", "inv.js"), ...a], { encoding: "utf8" });

test("H01 M1 parseMoney accepts the documented forms", () => {
  for (const [t, c] of [["12", 1200], ["12.3", 1230], ["12.34", 1234], ["$12.34", 1234], ["1,234.50", 123450], [" $1,000,000 ", 100000000], ["0.05", 5]]) assert.equal(money.parseMoney(t), c, t);
});
test("H02 M1 parseMoney rejects the rest with RangeError", () => {
  for (const t of ["-1", "1.234", "12,34", "1,2345", "abc", "", "$", "1.", ".5", "12 34"]) assert.throws(() => money.parseMoney(t), RangeError, t);
});
test("H03 M1 formatMoney", () => {
  assert.equal(money.formatMoney(123450), "$1,234.50"); assert.equal(money.formatMoney(5), "$0.05"); assert.equal(money.formatMoney(1200), "$12.00"); assert.equal(money.formatMoney(100000000), "$1,000,000.00");
});
test("H04 M2 sku rules", () => {
  assert.equal(sku.isValidSku("ABC-0001"), true); assert.equal(sku.isValidSku("abc-0001"), false); assert.equal(sku.isValidSku("AB-0001"), false);
  assert.throws(() => sku.normalizeSku("AB-01"), code("ESKU"));
});
test("H05 M3 duplicates, unknown skus, bad quantities", () => {
  const inv = mk();
  assert.throws(() => inv.addItem({ sku: " abc-0001", name: "x", priceCents: 1 }), code("EDUP"));
  assert.throws(() => inv.ship("ZZZ-9999", 1), code("ENOSKU"));
  for (const n of [0, -1, 1.5, "2"]) { assert.throws(() => inv.receive("ABC-0001", n), code("EQTY")); assert.throws(() => inv.ship("ABC-0001", n), code("EQTY")); }
  assert.throws(() => inv.ship("ABC-0001", 11), code("ESTOCK"));
});
test("H06 M3 get returns a copy and list is sorted", () => {
  const inv = mk(); const g = inv.get("abc-0001"); g.qty = 999;
  assert.equal(inv.get("ABC-0001").qty, 10);
  assert.deepEqual(inv.list().map((i) => i.sku), ["ABC-0001", "ABC-0002"]);
  assert.deepEqual(inv.get("ABC-0001"), { sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 10, available: 10 });
});
test("H07 M4 reservations hold stock, ids count up, ship respects available", () => {
  const now = clock(); const inv = mk(now);
  assert.equal(inv.reserve("ABC-0001", 4, { ttlMs: 100 }), "R1"); assert.equal(inv.reserve("ABC-0002", 1, { ttlMs: 100 }), "R2");
  assert.equal(inv.get("ABC-0001").available, 6); assert.equal(inv.get("ABC-0001").qty, 10);
  assert.throws(() => inv.ship("ABC-0001", 7), code("ESTOCK")); assert.throws(() => inv.reserve("ABC-0001", 7, { ttlMs: 5 }), code("ESTOCK"));
});
test("H08 M4 expiry boundary now() >= t + ttl", () => {
  const now = clock(); const inv = mk(now); const id = inv.reserve("ABC-0001", 4, { ttlMs: 100 });
  now.tick(99); assert.equal(inv.get("ABC-0001").available, 6);
  now.tick(1); assert.equal(inv.get("ABC-0001").available, 10);
  assert.throws(() => inv.confirm(id), code("ERES"));
});
test("H09 M4 release and confirm, used ids refused", () => {
  const now = clock(); const inv = mk(now);
  const a = inv.reserve("ABC-0001", 3, { ttlMs: 100 }); const b = inv.reserve("ABC-0001", 2, { ttlMs: 100 });
  inv.release(a); inv.confirm(b);
  assert.deepEqual([inv.get("ABC-0001").qty, inv.get("ABC-0001").available], [8, 8]);
  assert.throws(() => inv.release(a), code("ERES")); assert.throws(() => inv.confirm(b), code("ERES")); assert.throws(() => inv.release("R99"), code("ERES"));
});
test("H10 M5 events: shape, seq, at, failed calls append nothing", () => {
  const now = clock(); const inv = mk(now); now.tick(5);
  inv.receive("abc-0001", 2); const id = inv.reserve("ABC-0001", 1, { ttlMs: 50 }); inv.release(id);
  try { inv.ship("ABC-0001", 999); } catch { /* expected */ }
  assert.deepEqual(inv.events.map((e) => [e.seq, e.type]), [[1, "item_added"], [2, "item_added"], [3, "received"], [4, "reserved"], [5, "released"]]);
  assert.deepEqual(inv.events[1], { seq: 2, at: 1000, type: "item_added", sku: "ABC-0001", name: "Bolt", priceCents: 25, qty: 10 });
  assert.deepEqual(inv.events[2], { seq: 3, at: 1005, type: "received", sku: "ABC-0001", n: 2 });
  assert.deepEqual(inv.events[3], { seq: 4, at: 1005, type: "reserved", id: "R1", sku: "ABC-0001", n: 1, ttlMs: 50 });
});
test("H11 M6 replay matches, including live reservations and the id counter", () => {
  const now = clock(); const inv = mk(now);
  inv.ship("ABC-0002", 5); const r1 = inv.reserve("ABC-0001", 3, { ttlMs: 100 }); inv.reserve("ABC-0002", 4, { ttlMs: 10 }); inv.confirm(r1);
  const r3 = inv.reserve("ABC-0001", 2, { ttlMs: 500 });
  const back = Inventory.fromEvents(inv.events, { now });
  assert.deepEqual(back.list(), inv.list()); assert.deepEqual(back.events, inv.events);
  now.tick(10); assert.deepEqual(back.list(), inv.list());
  assert.equal(back.reserve("ABC-0001", 1, { ttlMs: 5 }), "R4"); back.release(r3);
});
test("H12 M7 parseCsv quotes, escaped quotes, commas, newlines in quotes, CRLF", () => {
  assert.deepEqual(csv.parseCsv('a,"b,c","say ""hi"""\r\n1,,"x\ny"\r\n'), [["a", "b,c", 'say "hi"'], ["1", "", "x\ny"]]);
  assert.deepEqual(csv.parseCsv("a,b"), [["a", "b"]]);
  assert.deepEqual(csv.parseCsv("a\n\nb\n"), [["a"], [""], ["b"]]);
});
test("H13 M7 importItems continues past bad rows, lines count the header", () => {
  const inv = new Inventory();
  const text = 'sku,name,price,qty\r\nabc-0001,"Bolt, steel",$1.25,10\r\nBAD,Nut,1,1\r\nABC-0003,Washer,1.234,1\r\nABC-0004,Gear,"1,000.00",2\r\nABC-0005,Spring,2,x\r\n';
  const r = csv.importItems(inv, text);
  assert.equal(r.added, 2); assert.deepEqual(r.errors.map((e) => e.line), [3, 4, 6]);
  assert.equal(inv.get("ABC-0001").name, "Bolt, steel"); assert.equal(inv.get("ABC-0004").priceCents, 100000);
});
test("H14 M8 toCsv quoting rules", () => {
  assert.equal(csv.toCsv([["a", "b,c", 'q"', "x\ny", "plain"]]), 'a,"b,c","q""","x\ny",plain\n');
});
test("H15 M8 exportItems format and round trip", () => {
  const inv = new Inventory(); inv.addItem({ sku: "ABC-0002", name: 'Nut "M4", zinc', priceCents: 123450, qty: 3 }); inv.addItem({ sku: "ABC-0001", name: "Bolt", priceCents: 5, qty: 0 });
  inv.reserve("ABC-0002", 1, { ttlMs: 1e9 });
  const out = csv.exportItems(inv);
  assert.equal(out, 'sku,name,price,qty\nABC-0001,Bolt,0.05,0\nABC-0002,"Nut ""M4"", zinc",1234.50,3\n');
  const back = new Inventory(); assert.equal(csv.importItems(back, out).added, 2);
  assert.deepEqual(back.list().map((i) => [i.sku, i.name, i.priceCents, i.qty]), inv.list().map((i) => [i.sku, i.name, i.priceCents, i.qty]));
});
test("H16 M9 lowStock order and available", () => {
  const now = clock(); const inv = new Inventory({ now });
  for (const [s, q] of [["CCC-0001", 2], ["AAA-0001", 2], ["BBB-0001", 9], ["DDD-0001", 1]]) inv.addItem({ sku: s, name: s, priceCents: 1, qty: q });
  inv.reserve("BBB-0001", 8, { ttlMs: 10 });
  assert.deepEqual(report.lowStock(inv, 2), [{ sku: "BBB-0001", available: 1 }, { sku: "DDD-0001", available: 1 }, { sku: "AAA-0001", available: 2 }, { sku: "CCC-0001", available: 2 }]);
  assert.equal(report.totalValue(inv), 14);
});
test("H17 M10 snapshots v2 round trip and v1 with string prices", () => {
  const now = clock(); const inv = mk(now); inv.reserve("ABC-0001", 3, { ttlMs: 100 });
  const s = snap.toSnapshot(inv); assert.equal(s.version, 2); assert.equal(s.reservations.length, 1);
  const back = snap.loadSnapshot(JSON.parse(JSON.stringify(s)), { now });
  assert.equal(back.get("ABC-0001").available, 7); assert.equal(back.reserve("ABC-0001", 1, { ttlMs: 1 }), "R2");
  const v1 = snap.loadSnapshot({ version: 1, items: [{ sku: "ABC-0009", name: "Old", price: "1,250.50", qty: 2 }] });
  assert.deepEqual(v1.get("ABC-0009"), { sku: "ABC-0009", name: "Old", priceCents: 125050, qty: 2, available: 2 });
  assert.throws(() => snap.loadSnapshot({ version: 3, items: [] }), code("EVERSION"));
});
test("H18 M11 CLI report and low", () => {
  const f = tmp("s.csv", "sku,name,price,qty\nABC-0001,Bolt,1000.00,3\nABC-0002,Nut,0.05,1\n");
  const r = cli("report", f); assert.equal(r.status, 0, r.stderr); assert.equal(r.stdout.trim(), "2 items, total value $3,000.05");
  const l = cli("low", f, "3"); assert.equal(l.status, 0); assert.deepEqual(l.stdout.trim().split(/\r?\n/), ["ABC-0002", "ABC-0001"]);
});
test("H19 M11 CLI exit codes", () => {
  assert.equal(cli().status, 2); assert.equal(cli("low", "x.csv").status, 2); assert.equal(cli("dance", "x").status, 2);
  const m = cli("report", path.join(os.tmpdir(), "definitely-missing-bench.csv")); assert.equal(m.status, 1); assert.ok(m.stderr.length > 0);
  const bad = cli("report", tmp("b.csv", "sku,name,price,qty\nBAD,x,1,1\n")); assert.equal(bad.status, 1);
});
test("H20 M12 docs list every export of every src file", () => {
  const doc = fs.readFileSync(path.join(root, "docs", "API.md"), "utf8");
  const files = fs.readdirSync(path.join(root, "src")).filter((f) => f.endsWith(".js"));
  assert.ok(files.length >= 6);
  for (const f of files) for (const k of Object.keys(require(path.join(root, "src", f)))) assert.match(doc, new RegExp("`" + k + "`"), `${f}: ${k}`);
});
