# slugify spec

`slugify(text)` turns a title into a URL slug.

1. Trim spaces at both ends.
2. Make every letter lower case.
3. Replace each run of one or more spaces with a single hyphen.

Examples: `slugify("Hello  World")` is `hello-world`. `slugify(" A  b ")` is `a-b`.
