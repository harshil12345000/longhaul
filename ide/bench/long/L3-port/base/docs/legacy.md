# qs-lite (legacy)

`parse(str, opts)`, `stringify(obj, opts)` and `parseAsync(str, opts, cb)`. Options and defaults:

| option | default |
|---|---|
| `delimiter` | `__DELIM__` |
| `depth` | `__DEPTH__` |
| `arrayLimit` | `__ARRAY_LIMIT__` |
| `allowDots` | `__ALLOW_DOTS__` |
| `arrayFormat` | `"indices"` |

Behaviour notes: `+` decodes as a space; bad percent escapes are kept as they are; repeated keys collect into an
array; `a[]` appends; an index above `arrayLimit` makes an object instead of an array; brackets past `depth` stay
as one literal key; the keys `__proto__`, `constructor` and `prototype` are dropped.
