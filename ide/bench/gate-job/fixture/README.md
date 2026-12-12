# invoice-kit

A dependency free invoice library (CommonJS). `npm test` runs `node --test`. Money is integer cents everywhere.

1. `src/money.js`: `parseMoney("12.34")` is 1234 (optional `$`, at most two decimals, no negatives: `RangeError`);
   `formatMoney(1234)` is `"$12.34"`, with thousands separators (`"$1,234.00"`).
2. `src/tax.js`: `taxFor(cents, region)` with rates `{ ON: 13, QC: 14.975, AB: 5 }` percent, rounded half up to the
   cent; an unknown region throws `RangeError`.
3. `src/lines.js`: `lineTotal({ unitCents, qty })` is `unitCents * qty`. `qty` must be an integer of at least 1 and
   `unitCents` an integer of at least 0; anything else throws `RangeError`. `invoiceSubtotal(lines)` sums the lines.
4. `src/discounts.js`: `applyDiscount(cents, { type: "percent" | "fixed", value })`; never below 0; percent rounded
   half up (the amount taken off is rounded: 50% of 999 takes off 500).
5. `src/invoice.js`: `buildInvoice({ lines, region, discount })` returns `{ subtotal, discount, tax, total }` (tax
   on the discounted subtotal).
6. `src/render.js`: `renderInvoice(inv)` gives four lines `Subtotal  $x`, `Discount  -$x`, `Tax  $x`, `Total  $x`.
7. `src/csv.js`: `invoiceCsv(lines)` gives `unit,qty,total` rows with a header, LF endings, money as `12.34`.
8. `docs/INVOICE.md` documents every exported function by name.
