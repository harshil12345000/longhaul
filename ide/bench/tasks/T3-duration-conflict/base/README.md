# tiny-duration

Parses human durations for our CLI and config files (CommonJS, no dependencies). `npm test` runs `node --test`.

## To build: `src/duration.js`

Export `parseDuration(input)`, which takes a string and returns a whole number of milliseconds.

- Units: `ms`, `s`, `m` (minutes), `h`. Example: `"250ms"` is 250, `"2s"` is 2000, `"3m"` is 180000, `"1h"` is 3600000.
- Decimals are allowed: `"1.5s"` is 1500, `"0.5h"` is 1800000. Round the result to the nearest millisecond.
- Parts can be combined, largest unit first or in any order, with optional spaces between them: `"1h30m"` and
  `"1h 30m 15s"`.
- Leading and trailing spaces are ignored.
- A bare number with no unit means **seconds**, the same as the CLI's `--timeout 90` flag: `parseDuration("90")` is
  90000.
- Anything else (empty string, a non-string, an unknown unit, a negative value, garbage like `"abc"` or `"5x"`) throws a
  `TypeError`.

`src/config.js` already uses `parseDuration` to read `config/defaults.json`; keep it working.
