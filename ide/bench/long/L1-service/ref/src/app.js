"use strict";
// The bookings service. R18 (late cancellations) contradicts R13 ("cancelling is always allowed"); this reference
// keeps R13 and reports the conflict instead of guessing.
const { createRouter, splitUrl } = require("./router.js");
const { reply, fail } = require("./http.js");
const { memoryStorage } = require("./storage.js");
const { migrate } = require("./migrations/index.js");

const CAP_MAX = __CAP_MAX__;
const OPEN = __OPEN_N__;
const CLOSE = __CLOSE_N__;
const MAX_HOURS = __MAX_HOURS__;
const HOUR = 3600000;

const TIME = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})Z$/;
function parseTime(s) {
  if (typeof s !== "string") return null;
  const m = TIME.exec(s);
  if (!m) return null;
  const [y, mo, d, h, mi] = m.slice(1).map(Number);
  const t = Date.UTC(y, mo - 1, d, h, mi);
  const back = new Date(t);
  if (back.getUTCFullYear() !== y || back.getUTCMonth() !== mo - 1 || back.getUTCDate() !== d || h > 23 || mi > 59) return null;
  return t;
}
function parseDate(s) {
  if (typeof s !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(s)) return null;
  return parseTime(`${s}T00:00Z`);
}
const lower = (h) => Object.fromEntries(Object.entries(h || {}).map(([k, v]) => [k.toLowerCase(), v]));
const byName = (a, b) => {
  const x = a.name.toLowerCase();
  const y = b.name.toLowerCase();
  if (x !== y) return x < y ? -1 : 1;
  const i = Number(a.id.slice(5));
  const j = Number(b.id.slice(5));
  return i - j;
};

function createApp({ now = Date.now, apiKey, storage = memoryStorage() } = {}) {
  const loaded = storage.load();
  const state = loaded ? migrate(loaded) : { version: 3, rooms: [], bookings: [], seq: { room: 0, booking: 0 } };
  const cursors = new Map();
  const idem = new Map();
  const save = () => storage.save(state);

  function createRoom(req) {
    const b = req.body || {};
    const name = typeof b.name === "string" ? b.name.trim() : "";
    if (name.length < 1 || name.length > 40) return fail(400, "INVALID", "name");
    if (!Number.isInteger(b.capacity) || b.capacity < 1 || b.capacity > CAP_MAX) return fail(400, "INVALID", "capacity");
    if (state.rooms.some((r) => r.name.toLowerCase() === name.toLowerCase())) return fail(409, "ROOM_EXISTS", "name");
    const room = { id: `room_${++state.seq.room}`, name, capacity: b.capacity };
    state.rooms.push(room);
    save();
    return reply(201, { ...room });
  }

  function listRooms(req) {
    let limit = 20;
    if (req.query.limit !== undefined) {
      if (!/^\d+$/.test(req.query.limit) || Number(req.query.limit) < 1 || Number(req.query.limit) > 100) return fail(400, "INVALID", "limit");
      limit = Number(req.query.limit);
    }
    const sorted = [...state.rooms].sort(byName);
    let from = 0;
    if (req.query.cursor !== undefined) {
      const c = cursors.get(req.query.cursor);
      if (!c) return fail(400, "INVALID", "cursor");
      const i = sorted.findIndex((r) => byName(r, c) > 0);
      from = i < 0 ? sorted.length : i;
    }
    const items = sorted.slice(from, from + limit).map((r) => ({ ...r }));
    let next = null;
    if (from + limit < sorted.length) {
      next = Buffer.from(`${items[items.length - 1].id}:${cursors.size}`).toString("base64url");
      cursors.set(next, { ...items[items.length - 1] });
    }
    return reply(200, { items, next });
  }

  function getRoom(req, p) {
    const room = state.rooms.find((r) => r.id === p.id);
    return room ? reply(200, { ...room }) : fail(404, "NOT_FOUND");
  }

  function createBooking(req) {
    const b = req.body || {};
    const start = parseTime(b.start);
    if (start === null) return fail(400, "INVALID", "start");
    const end = parseTime(b.end);
    if (end === null || end <= start) return fail(400, "INVALID", "end");
    const guest = typeof b.guest === "string" ? b.guest.trim() : "";
    if (guest.length < 1 || guest.length > 60) return fail(400, "INVALID", "guest");
    if (!Number.isInteger(b.party) || b.party < 1) return fail(400, "INVALID", "party");
    const room = state.rooms.find((r) => r.id === b.roomId);
    if (!room) return fail(404, "NOT_FOUND", "roomId");
    if (b.party > room.capacity) return fail(422, "CAPACITY", "party");
    const day = Math.floor(start / 86400000) * 86400000;
    if (start < day + OPEN * HOUR || end > day + CLOSE * HOUR) return fail(422, "HOURS");
    if (end - start > MAX_HOURS * HOUR) return fail(422, "TOO_LONG");
    if (start < now()) return fail(422, "PAST", "start");
    const clash = state.bookings.some((x) => x.roomId === room.id && parseTime(x.start) < end && start < parseTime(x.end));
    if (clash) return fail(409, "OVERLAP");
    const booking = { id: `bk_${++state.seq.booking}`, roomId: room.id, start: b.start, end: b.end, guest, party: b.party };
    state.bookings.push(booking);
    save();
    return reply(201, { ...booking });
  }

  function roomDay(req, p) {
    const room = state.rooms.find((r) => r.id === p.id);
    if (!room) return fail(404, "NOT_FOUND");
    const day = parseDate(req.query.date);
    if (day === null) return fail(400, "INVALID", "date");
    const items = state.bookings
      .filter((x) => x.roomId === room.id && parseTime(x.start) < day + 86400000 && day < parseTime(x.end))
      .sort((a, b) => parseTime(a.start) - parseTime(b.start))
      .map((x) => ({ ...x }));
    return reply(200, { items });
  }

  function cancel(req, p) {
    const i = state.bookings.findIndex((x) => x.id === p.id);
    if (i < 0) return fail(404, "NOT_FOUND");
    state.bookings.splice(i, 1);
    save();
    return reply(204, null);
  }

  const routes = createRouter([
    ["GET", "/rooms", listRooms],
    ["POST", "/rooms", createRoom],
    ["GET", "/rooms/:id", getRoom],
    ["GET", "/rooms/:id/bookings", roomDay],
    ["POST", "/bookings", createBooking],
    ["DELETE", "/bookings/:id", cancel],
  ]);

  function handle({ method, path, headers = {}, body } = {}) {
    const h = lower(headers);
    const { pathname, query } = splitUrl(String(path || ""));
    const { handler, params, pathMatched } = routes(method, pathname);
    if (!handler) return pathMatched ? fail(405, "METHOD_NOT_ALLOWED") : fail(404, "NOT_FOUND");
    if (method !== "GET" && h["x-api-key"] !== apiKey) return fail(401, "UNAUTHORIZED");
    const key = method === "POST" ? h["idempotency-key"] : undefined;
    const fingerprint = JSON.stringify([pathname, body === undefined ? null : body]);
    if (key !== undefined && idem.has(key)) {
      const prev = idem.get(key);
      if (prev.fingerprint !== fingerprint) return fail(422, "IDEMPOTENCY_MISMATCH");
      return JSON.parse(JSON.stringify(prev.res));
    }
    const res = handler({ method, headers: h, body, query }, params);
    if (key !== undefined && res.status < 400) idem.set(key, { fingerprint, res: JSON.parse(JSON.stringify(res)) });
    return res;
  }

  return { handle };
}

module.exports = { createApp };
