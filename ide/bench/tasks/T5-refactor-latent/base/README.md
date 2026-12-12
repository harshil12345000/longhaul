# tiny-report

Request statistics for our dashboard (CommonJS, no dependencies). `npm test` runs `node --test`.

## Refactor request

`src/report.js` has two report functions that each carry their own copy of the same statistics code. Clean it up:

1. Create `src/stats.js` exporting:
   - `mean(values)`: the arithmetic mean, `null` for an empty array.
   - `median(values)`: as documented in `report.js`, `null` for an empty array.
   - `percentile(values, p)`: the nearest rank percentile, the value at rank `ceil(p / 100 * n)` in numeric order;
     `null` for an empty array. `p` must be a number with `0 < p <= 100`, otherwise it throws a `RangeError`.
   None of them may modify the array they are given.
2. `latencyReport` and `sizeReport` use these helpers. No sorting, summing or percentile code stays in `report.js`.
3. Keep the output of both reports exactly as documented. The documented contract (the JSDoc in `report.js`) must
   hold for every input after the refactor, not only for the inputs in the tests.
