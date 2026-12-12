"use strict";
const { fail } = require("./errors.js");
const { normalizeSku } = require("./sku.js");
const posInt = (n) => {
  if (!Number.isInteger(n) || n <= 0) throw fail("EQTY", `bad quantity: ${n}`);
};
class Inventory {
  constructor({ now = Date.now } = {}) {
    this.now = now;
    this.items = new Map();
    this.reservations = new Map();
    this.nextRes = 1;
    this.events = [];
  }
  _log(type, data) {
    this.events.push({ seq: this.events.length + 1, at: this.now(), type, ...data });
  }
  _item(sku) {
    const it = this.items.get(normalizeSku(sku));
    if (!it) throw fail("ENOSKU", `unknown sku: ${sku}`);
    return it;
  }
  _active(r) {
    return !r.used && this.now() < r.at + r.ttlMs;
  }
  _held(sku) {
    let n = 0;
    for (const r of this.reservations.values()) if (r.sku === sku && this._active(r)) n += r.n;
    return n;
  }
  _available(it) {
    return it.qty - this._held(it.sku);
  }
  addItem({ sku, name, priceCents, qty = 0 }) {
    const s = normalizeSku(sku);
    if (this.items.has(s)) throw fail("EDUP", `duplicate sku: ${s}`);
    if (!Number.isInteger(qty) || qty < 0) throw fail("EQTY", `bad quantity: ${qty}`);
    this.items.set(s, { sku: s, name, priceCents, qty });
    this._log("item_added", { sku: s, name, priceCents, qty });
  }
  receive(sku, n) {
    const it = this._item(sku);
    posInt(n);
    it.qty += n;
    this._log("received", { sku: it.sku, n });
  }
  ship(sku, n) {
    const it = this._item(sku);
    posInt(n);
    if (n > this._available(it)) throw fail("ESTOCK", `not enough ${it.sku}`);
    it.qty -= n;
    this._log("shipped", { sku: it.sku, n });
  }
  reserve(sku, n, { ttlMs } = {}) {
    const it = this._item(sku);
    posInt(n);
    if (n > this._available(it)) throw fail("ESTOCK", `not enough ${it.sku}`);
    const id = `R${this.nextRes++}`;
    this.reservations.set(id, { id, sku: it.sku, n, ttlMs, at: this.now(), used: false });
    this._log("reserved", { id, sku: it.sku, n, ttlMs });
    return id;
  }
  _res(id) {
    const r = this.reservations.get(id);
    if (!r || !this._active(r)) throw fail("ERES", `no active reservation ${id}`);
    return r;
  }
  release(id) {
    const r = this._res(id);
    r.used = true;
    this._log("released", { id });
  }
  confirm(id) {
    const r = this._res(id);
    r.used = true;
    this.items.get(r.sku).qty -= r.n;
    this._log("confirmed", { id });
  }
  get(sku) {
    const it = this._item(sku);
    return { ...it, available: this._available(it) };
  }
  list() {
    return [...this.items.keys()].sort().map((s) => this.get(s));
  }
  static fromEvents(events, { now = Date.now } = {}) {
    const inv = new Inventory({ now });
    const r = inv.reservations;
    for (const e of events) {
      if (e.type === "item_added") inv.items.set(e.sku, { sku: e.sku, name: e.name, priceCents: e.priceCents, qty: e.qty });
      else if (e.type === "received") inv.items.get(e.sku).qty += e.n;
      else if (e.type === "shipped") inv.items.get(e.sku).qty -= e.n;
      else if (e.type === "reserved") {
        r.set(e.id, { id: e.id, sku: e.sku, n: e.n, ttlMs: e.ttlMs, at: e.at, used: false });
        inv.nextRes = Math.max(inv.nextRes, Number(e.id.slice(1)) + 1);
      } else if (e.type === "released") r.get(e.id).used = true;
      else if (e.type === "confirmed") {
        const x = r.get(e.id);
        x.used = true;
        inv.items.get(x.sku).qty -= x.n;
      }
      inv.events.push({ ...e });
    }
    return inv;
  }
}
module.exports = { Inventory };
