"use strict";
const { fail } = require("./errors.js");
const { Inventory } = require("./inventory.js");
const { parseMoney } = require("./money.js");
function toSnapshot(inv) {
  return {
    version: 2,
    items: inv.list().map(({ sku, name, priceCents, qty }) => ({ sku, name, priceCents, qty })),
    reservations: [...inv.reservations.values()].map((r) => ({ ...r })),
  };
}
function loadSnapshot(data, { now = Date.now } = {}) {
  if (!data || (data.version !== 1 && data.version !== 2)) throw fail("EVERSION", `unsupported snapshot version ${data && data.version}`);
  const inv = new Inventory({ now });
  for (const it of data.items) inv.addItem({ sku: it.sku, name: it.name, priceCents: data.version === 1 ? parseMoney(it.price) : it.priceCents, qty: it.qty });
  if (data.version === 2)
    for (const r of data.reservations || []) {
      inv.reservations.set(r.id, { ...r });
      inv.nextRes = Math.max(inv.nextRes, Number(String(r.id).slice(1)) + 1);
    }
  return inv;
}
module.exports = { toSnapshot, loadSnapshot };
