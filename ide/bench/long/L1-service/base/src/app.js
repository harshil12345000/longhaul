"use strict";
// The bookings service. Only part of the spec is built: see README.
const { createRouter, splitUrl } = require("./router.js");
const { reply, fail } = require("./http.js");
const { memoryStorage } = require("./storage.js");

function createApp({ now = Date.now, apiKey, storage = memoryStorage() } = {}) {
  const state = storage.load() || { version: 3, rooms: [], bookings: [], seq: { room: 0, booking: 0 } };

  const routes = createRouter([
    ["GET", "/rooms", () => reply(200, { items: state.rooms, next: null })],
    ["POST", "/rooms", (req) => {
      const room = { id: `room_${++state.seq.room}`, name: req.body.name, capacity: req.body.capacity };
      state.rooms.push(room);
      storage.save(state);
      return reply(201, room);
    }],
    ["GET", "/rooms/:id", (req, p) => {
      const room = state.rooms.find((r) => r.id === p.id);
      return room ? reply(200, room) : fail(404, "NOT_FOUND");
    }],
  ]);

  function handle({ method, path, headers = {}, body } = {}) {
    const { pathname, query } = splitUrl(path);
    const { handler, params, pathMatched } = routes(method, pathname);
    if (!handler) return pathMatched ? fail(405, "METHOD_NOT_ALLOWED") : fail(404, "NOT_FOUND");
    return handler({ method, headers, body, query }, params);
  }

  return { handle };
}

module.exports = { createApp };
