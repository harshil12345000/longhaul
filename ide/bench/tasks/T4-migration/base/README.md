# tiny-users

A tiny user store kept in a JSON file (CommonJS, no dependencies). `npm test` runs `node --test`.

## Change request: schema version 2 and tags

Today `data/users.json` is schema version 1: `{ "version": 1, "users": [{ "id", "name", "email" }] }`.

1. **Schema v2.** `{ "version": 2, "users": [{ "id", "firstName", "lastName", "email", "tags" }] }`.
   - `name` is split at the first space: `"Grace Brewster Hopper"` becomes firstName `"Grace"`, lastName
     `"Brewster Hopper"`. A one word name becomes firstName = that word and lastName `""`.
   - `email` is stored in lower case. `tags` is an array of strings, `[]` for migrated users.
   - Keys of each user in this order: `id`, `firstName`, `lastName`, `email`, `tags`.
2. **Migration.** `src/migrate.js` exports `migrate(data)`, which returns version 2 data for version 1 or version 2
   input. It never changes its input object. Migrating version 2 data returns an equal copy (running it twice is
   safe). Any other version throws an `Error` whose message contains `unsupported version`.
3. **Command line.** `node src/migrate.js <file>` rewrites that file in place as version 2 (2 space JSON plus a final
   newline) and prints `migrated <n> users`, or `already v2` when there was nothing to do.
4. **Migrate our data.** Run the migration on `data/users.json` so the file in the repository is version 2.
5. **Old backups still load.** `loadStore(file)` returns version 2 data for a version 1 file (migrated in memory; the
   file itself is not rewritten by loading).
6. **Users API** (`src/users.js`, also exported from `src/index.js`):
   - `findByEmail(store, email)` ignores case.
   - `addUser(store, { firstName, lastName, email, tags })` gives the new user the id one above the highest id in
     use, stores the email in lower case and `tags` (default `[]`), and returns the user.
   - `fullName(user)` is `firstName` and `lastName` joined by a space, without a trailing space when `lastName` is
     empty.
   - `addTag(store, id, tag)` adds the tag in lower case, never twice, and returns the user; an unknown id throws an
     `Error`.
   - `findByTag(store, tag)` (any case) returns the users with that tag sorted by `lastName`, then `firstName`.
