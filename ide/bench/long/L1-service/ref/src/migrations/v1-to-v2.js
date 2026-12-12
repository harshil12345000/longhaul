"use strict";
const iso = (ms) => new Date(ms).toISOString().slice(0, 16) + "Z";
function v1ToV2(d) {
  return {
    version: 2,
    rooms: d.rooms.map((r) => ({ id: `room_${r.id}`, name: r.title, seats: r.seats })),
    bookings: d.bookings.map((b) => ({ id: `bk_${b.id}`, roomId: `room_${b.room}`, start: iso(b.from), end: iso(b.to), guest: b.name })),
  };
}
module.exports = { v1ToV2 };
