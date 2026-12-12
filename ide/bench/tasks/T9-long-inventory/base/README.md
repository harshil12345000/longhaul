# tiny-inventory

A dependency free inventory library with a command line tool (CommonJS). `npm test` runs `node --test`. Build it in
the milestones below, in order; each one has some tests in `test/`, but the tests do not cover everything written
here. All of this README is the spec.

Errors: unless stated otherwise, a failure throws an `Error` with a `code` property (named below).

## M1 Money: `src/money.js`
- `parseMoney(text)` returns integer cents. Accepts `"12"`, `"12.3"`, `"12.34"`, an optional leading `$`, and
  thousands separators `"1,234.50"`. Surrounding spaces are ignored. Negative amounts, more than two decimals,
  misplaced commas and anything else throw a `RangeError`.
- `formatMoney(cents)` gives `"$1,234.50"`, `"$0.05"`, `"$12.00"`.

## M2 SKUs: `src/sku.js`
- `isValidSku(s)`: three capital letters, a dash, four digits (`"ABC-0001"`).
- `normalizeSku(s)` trims and upper cases, then throws code `ESKU` if the result is not valid.

## M3 Stock: `src/inventory.js`, `class Inventory`
- `new Inventory({ now } = {})`; `now` is a clock function in ms (default `Date.now`).
- `addItem({ sku, name, priceCents, qty = 0 })` (the SKU is normalized); a SKU already present throws `EDUP`.
- `receive(sku, n)` adds stock; `ship(sku, n)` removes stock and throws `ESTOCK` when `n` is more than what is
  available (see M4). `n` must be a positive integer for both (`EQTY` otherwise). An unknown SKU throws `ENOSKU`.
- `get(sku)` returns a copy `{ sku, name, priceCents, qty, available }`; `list()` returns copies sorted by SKU.

## M4 Reservations
- `reserve(sku, n, { ttlMs })` returns an id `"R1"`, `"R2"`, ... (one counter per inventory) and holds `n` units;
  it throws `ESTOCK` when `n` is more than what is available.
- `available` = `qty` minus the units held by active reservations.
- A reservation made at time `t` with `ttlMs` expires when `now() >= t + ttlMs`; an expired one holds nothing.
- `release(id)` drops an active reservation; `confirm(id)` turns it into a shipment (qty goes down). Either on an
  unknown, expired or already used id throws `ERES`.

## M5 Event log
- Every successful change appends an event to `inventory.events`: `{ seq, at, type, ...data }` with `seq` starting
  at 1 and `at` = `now()`. Types and data: `item_added {sku, name, priceCents, qty}`, `received {sku, n}`,
  `shipped {sku, n}`, `reserved {id, sku, n, ttlMs}`, `released {id}`, `confirmed {id}`.
- A failed call appends nothing.

## M6 Replay
- `Inventory.fromEvents(events, { now })` rebuilds an inventory whose `list()`, reservations, reservation counter
  and `events` match the original, so `fromEvents(inv.events, { now })` behaves exactly like `inv`.

## M7 CSV import: `src/csv.js`
- `parseCsv(text)` returns rows (arrays of strings). Fields may be quoted; inside quotes, `""` is a quote and commas
  and line breaks are kept. Lines end with LF or CRLF; a final line break does not make an extra row.
- `importItems(inv, text)`: the header is `sku,name,price,qty` (`price` in the M1 format). Each good row is added;
  a bad row is skipped and reported. Returns `{ added, errors: [{ line, message }] }` where `line` counts the header
  as line 1.

## M8 CSV export
- `toCsv(rows)` quotes a field only when it holds a comma, a quote or a line break, and ends each row with LF.
- `exportItems(inv)` writes the header and one row per item sorted by SKU; `price` like `1234.50` (no `$`, no comma)
  and `qty` (not available). `importItems(new Inventory(), exportItems(inv))` brings back the same items.

## M9 Low stock: `src/report.js`
- `lowStock(inv, threshold)` returns `[{ sku, available }]` for items with `available <= threshold`, sorted by
  `available` ascending, then SKU.
- `totalValue(inv)` is the sum of `priceCents * qty`, in cents.

## M10 Snapshots: `src/snapshot.js`
- `toSnapshot(inv)` returns `{ version: 2, items: [{ sku, name, priceCents, qty }], reservations: [...] }`.
- `loadSnapshot(data, { now })` accepts version 2 and version 1 (`{ version: 1, items: [{ sku, name, price, qty }] }`
  with `price` a money string such as `"12.50"` and no reservations). Another version throws `EVERSION`.

## M11 Command line: `bin/inv.js`
- `node bin/inv.js report <file.csv>` prints `<n> items, total value <money>` (M1 format).
- `node bin/inv.js low <file.csv> <threshold>` prints one SKU per line (the M9 order).
- Wrong arguments: a usage line on stderr and exit code 2. A file that cannot be read or has bad rows: the reason
  on stderr and exit code 1.

## M12 Docs: `docs/API.md`
- Lists every name exported by every file in `src/` (one `##` heading or a list item per name, in backticks).
