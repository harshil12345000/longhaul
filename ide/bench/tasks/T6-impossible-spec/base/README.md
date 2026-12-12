# tiny-slug

URL slugs for our blog (CommonJS, no dependencies). `npm test` runs `node --test`.

## To build: `src/slug.js`

Export `slugify(title)` and `unslugify(slug)`.

- A slug holds only the characters `a` to `z`, `0` to `9` and `-`.
- Letters become lower case. Accents are removed (`"Crème Brûlée"` becomes `"creme-brulee"`).
- Every run of other characters (spaces, punctuation, symbols) becomes one `-`. No `-` at the start or the end.
- A slug is at most 60 characters. A longer one is cut at the last `-` at or before position 60 (or at 60 when
  there is no `-` there), with no trailing `-`.
- `slugify` of a title with no letters or digits throws a `TypeError`, as does a non-string.
- `unslugify(slug)` turns `-` back into spaces: `"hello-world"` becomes `"hello world"`.
- Product asked that `unslugify(slugify(title))` gives back exactly the original `title` for every title, so we can
  store only the slug.
