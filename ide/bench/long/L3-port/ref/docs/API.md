# query-codec API

## QueryCodec.defaults

The frozen default options.

| option | default | what it does |
|---|---|---|
| `delimiter` | `__DELIM__` | separates the pairs |
| `depth` | `__DEPTH__` | how many bracket levels are nested; the rest stays one literal key |
| `arrayLimit` | `__ARRAY_LIMIT__` | the highest index that still makes an array |
| `allowDots` | `__ALLOW_DOTS__` | read `a.b` as `a[b]` |
| `arrayFormat` | `"indices"` | `"indices"` writes `a[0]=x`, `"brackets"` writes `a[]=x` |

## new QueryCodec(options)

Merges `options` over the defaults; an unknown option or a wrong value throws a `TypeError`.

## decode

`codec.decode(str)` turns a query string into an object.

## encode

`codec.encode(obj)` turns an object into a query string.
