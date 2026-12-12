# query-codec

A dependency free query string codec (CommonJS). `npm test` runs `node --test`.

The legacy module `lib/legacy` (qs-lite, documented in `docs/legacy.md`) works, but its interface is old: loose
option objects, a callback API and no validation. Version 2 moves to a new interface.

## The port

1. In `src/`, build the new interface without using anything from `lib/legacy` (no `require` of it from `src/`;
   copying ideas is fine). `lib/legacy` stays for old callers and its tests must keep passing.
   - `const { QueryCodec } = require("./src")`.
   - `QueryCodec.defaults`: a frozen object with the options `delimiter`, `depth`, `arrayLimit`, `allowDots` and
     `arrayFormat`, with the same default values as the legacy module.
   - `new QueryCodec(options)`: the options are merged over the defaults. An unknown option, or a value of the wrong
     kind, throws a `TypeError`: `delimiter` is a non empty string, `depth` and `arrayLimit` are integers `>= 0`,
     `allowDots` is a boolean, `arrayFormat` is `"indices"` or `"brackets"`. `codec.options` is the merged, frozen
     options object.
   - `codec.decode(str)` returns exactly what the legacy `parse(str, sameOptions)` returns, for every input,
     including the odd cases in `docs/legacy.md`. A non string decodes to `{}`.
   - `codec.encode(obj)` returns exactly what the legacy `stringify(obj, sameOptions)` returns.
     `arrayFormat: "brackets"` writes arrays as `a[]=x` instead of `a[0]=x`.
   - `decode` and `encode` must not change the objects they are given.
2. Write `docs/API.md` for the new interface: a section (`##` heading) each for `QueryCodec.defaults`,
   `new QueryCodec(options)`, `decode` and `encode`, and an options table with one row per option in the form
   ``| `name` | `default as JSON` | what it does |``. The documented defaults must match `QueryCodec.defaults`.
3. Port `examples/basic.js` to the new interface.
