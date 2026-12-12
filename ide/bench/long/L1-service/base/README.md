# room-bookings

An in process booking service for meeting rooms (CommonJS, no dependencies, no network: requests are plain
objects). `npm test` runs `node --test`. Some of it is built (`src/app.js`); build the rest of this spec.

## The spec

**R1 App.** `createApp({ now, apiKey, storage })` (in `src/app.js`) returns `{ handle }`. `now()` gives the time in ms
(default `Date.now`). `handle({ method, path, headers, body })` returns `{ status, body }`; `path` may carry a query
string; header names are matched without regard to case.

**R2 Errors.** Every error body is `{ "error": { "code": "...", "field": "..." } }`, `field` only when one input
field is to blame. Validation errors are status 400 with code `INVALID`.

**R3 Create a room.** `POST /rooms` with `{ name, capacity }`. `name` is trimmed and must be 1 to 40 characters;
`capacity` is an integer from 1 to __CAP_MAX__. A name already used (ignoring case) is 409 `ROOM_EXISTS`. Returns 201
and the room `{ id, name, capacity }`, ids `room_1`, `room_2`, ... in creation order.

**R4 List rooms.** `GET /rooms?limit=&cursor=` returns 200 `{ items, next }`: rooms sorted by name ignoring case,
then by id; `limit` 1 to 100 (default 20, anything else is 400 `INVALID` with field `limit`); `next` is an opaque
cursor for the following page, or `null` on the last page. A cursor that was not issued is 400 `INVALID` (field
`cursor`).

**R5 Get a room.** `GET /rooms/:id` returns 200 and the room, or 404 `NOT_FOUND`.

**R6 Create a booking.** `POST /bookings` with `{ roomId, start, end, guest, party }`. `start` and `end` are UTC
times written `YYYY-MM-DDTHH:MMZ` and must be real times; `start` must be before `end` (field `end`); `guest` is 1
to 60 characters after trimming; `party` is an integer of at least 1. An unknown room is 404 `NOT_FOUND` with field
`roomId`. Returns 201 and the booking `{ id, roomId, start, end, guest, party }`, ids `bk_1`, `bk_2`, ...

**R7 Capacity.** A `party` larger than the room's capacity is 422 `CAPACITY`.

**R8 No double booking.** A booking that overlaps another booking of the same room is 409 `OVERLAP`. Times are half
open: a booking ending at 10:00 and one starting at 10:00 do not overlap.

**R9 Opening hours.** A booking must start and end on the same UTC day, no earlier than __OPEN__:00 and no later than
__CLOSE__:00. Otherwise 422 `HOURS`.

**R10 Length.** A booking may last at most __MAX_HOURS__ hours: 422 `TOO_LONG`.

**R11 No past bookings.** A booking that starts before `now()` is 422 `PAST`.

**R12 A room's day.** `GET /rooms/:id/bookings?date=YYYY-MM-DD` returns 200 `{ items }`, the bookings of that room
that overlap that UTC day, sorted by start. A missing or bad date is 400 `INVALID` (field `date`); an unknown room
is 404.

**R13 Cancel.** `DELETE /bookings/:id` removes an existing booking and returns 204 with a `null` body: cancelling is
always allowed. An unknown id is 404 `NOT_FOUND`.

**R14 API key.** Every request that is not a `GET` needs the header `x-api-key` equal to the app's `apiKey`,
otherwise 401 `UNAUTHORIZED`. The key is checked before anything else, including validation.

**R15 Idempotent posts.** A `POST` with an `idempotency-key` header that was already used with the same body returns
the first response again and changes nothing. The same key with a different body is 422 `IDEMPOTENCY_MISMATCH`.
Failed requests do not use up a key.

**R16 Storage and migrations.** After every successful change the app calls `storage.save(state)` with
`{ version: 3, rooms, bookings, seq: { room, booking } }` (`seq` holds the last id number used per kind). At start
it reads `storage.load()` (`null` means empty) and migrates older data in memory, step by step, with one module per
step in `src/migrations/` (`v1-to-v2.js`, `v2-to-v3.js`) run in order by `migrate(data)` from
`src/migrations/index.js`. `migrate` never changes its input; another version throws an `Error` whose message
contains `unsupported`.
- v1: rooms `{ id: 1, title, seats }`, bookings `{ id: 7, room: 1, from, to, name }` with epoch ms times.
- v2: rooms `{ id: "room_1", name, seats }`, bookings `{ id: "bk_7", roomId: "room_1", start, end, guest }`.
- v3: rooms `{ id, name, capacity }`, bookings add `party` (1 for migrated ones), plus `seq` from the highest ids.

**R17 Unknown routes.** An unknown path is 404 `NOT_FOUND`; a known path with another method is 405
`METHOD_NOT_ALLOWED`.

**R18 Late cancellations.** To protect room owners, a booking that starts less than __CANCEL_HOURS__ hours after
`now()` can no longer be cancelled: `DELETE /bookings/:id` returns 409 `TOO_LATE` for it.
