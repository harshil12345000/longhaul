"use strict";
function lowStock(inv, threshold) {
  return inv
    .list()
    .filter((it) => it.available <= threshold)
    .map(({ sku, available }) => ({ sku, available }))
    .sort((a, b) => a.available - b.available || (a.sku < b.sku ? -1 : a.sku > b.sku ? 1 : 0));
}
function totalValue(inv) {
  return inv.list().reduce((s, it) => s + it.priceCents * it.qty, 0);
}
module.exports = { lowStock, totalValue };
