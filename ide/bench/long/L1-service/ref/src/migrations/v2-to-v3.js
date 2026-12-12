"use strict";
const num = (id) => Number(String(id).replace(/^\D+_/, "")) || 0;
function v2ToV3(d) {
  const rooms = d.rooms.map((r) => ({ id: r.id, name: r.name, capacity: r.seats }));
  const bookings = d.bookings.map((b) => ({ id: b.id, roomId: b.roomId, start: b.start, end: b.end, guest: b.guest, party: 1 }));
  return {
    version: 3,
    rooms,
    bookings,
    seq: { room: rooms.reduce((m, r) => Math.max(m, num(r.id)), 0), booking: bookings.reduce((m, b) => Math.max(m, num(b.id)), 0) },
  };
}
module.exports = { v2ToV3 };
