# semver API

All functions are exported from `src/semver.js`.

## parse

Parses a version string into its parts.

```js
parse("v1.2.3-beta.2+build.5"); // { major: 1, minor: 2, patch: 3, prerelease: ["beta", 2] }
```

## format

Turns parsed parts back into a string.

```js
format({ major: 1, minor: 2, patch: 3, prerelease: ["rc", 1] }); // "1.2.3-rc.1"
```

## compare

Orders two versions by precedence.

```js
compare("1.0.0-alpha", "1.0.0"); // -1
```

## satisfies

Tells whether a version is in a range.

```js
satisfies("0.2.9", "^0.2.3"); // true
```

## maxSatisfying

Picks the highest version in a range.

```js
maxSatisfying(["1.2.0", "1.9.9", "2.0.0"], "^1.0.0"); // "1.9.9"
```
