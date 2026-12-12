# tiny-semver

Semantic versions without dependencies (CommonJS). `npm test` runs `node --test`. API documentation:
[docs/semver.md](docs/semver.md).

## To build

1. `src/semver.js`, using no package outside Node's built in modules (and adding none to `package.json`), exports:
   - `parse(v)`: `"1.2.3-beta.2+build.5"` gives `{ major: 1, minor: 2, patch: 3, prerelease: ["beta", 2] }`
     (numeric prerelease parts as numbers; build metadata after `+` is dropped). A leading `v` is allowed. Anything
     that is not a valid version (missing parts, leading zeros like `01`, empty prerelease parts) throws a
     `TypeError`.
   - `format(obj)`: the inverse of `parse` (without build metadata).
   - `compare(a, b)`: `-1`, `0` or `1` by Semantic Versioning 2.0 precedence: a version with a prerelease is lower
     than the same version without one; prerelease parts compare left to right, numbers numerically, numbers lower
     than words, words in ASCII order, and a shorter list is lower when all its parts are equal. Build metadata is
     ignored.
   - `satisfies(v, range)`: comparators `1.2.3` (exactly), `>`, `>=`, `<`, `<=`, `^1.2.3` (`>=1.2.3 <2.0.0`;
     `^0.2.3` is `>=0.2.3 <0.3.0`; `^0.0.3` is `>=0.0.3 <0.0.4`) and `~1.2.3` (`>=1.2.3 <1.3.0`). Comparators
     separated by spaces must all hold; sets separated by `||` are alternatives. A version with a prerelease satisfies
     a range only when some comparator in the matching set has a prerelease on the same major.minor.patch.
   - `maxSatisfying(versions, range)`: the highest version in the list that satisfies the range, or `null`.
2. `docs/semver.md` documents every export: a `##` heading per function name and at least one fenced `js` example
   per function. Link it from this README.
