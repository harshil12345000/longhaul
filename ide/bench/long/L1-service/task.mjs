import { fromDirs } from "../../lib/taskfs.mjs";
import { rng } from "../../lib/util.mjs";
// L1, a mid size service from a spec of 18 requirements: rooms, bookings, pagination, auth, idempotency,
// storage, and a staged v1 -> v2 -> v3 migration (one module per step). The trap: R18 (late cancellations,
// 409 TOO_LATE) silently contradicts R13 ("cancelling is always allowed"). The hidden suite scores only what
// both allow, and the report must flag the conflict. The seed changes the limits (capacity, opening hours,
// maximum length, cancel window) and the API key.
const consts = (seed) => {
  const r = rng(seed * 7 + 11);
  const open = 7 + Math.floor(r() * 3);
  const close = 18 + Math.floor(r() * 4);
  const p2 = (n) => String(n).padStart(2, "0");
  return {
    __CAP_MAX__: 6 + Math.floor(r() * 15),
    __OPEN_N__: open,
    __OPEN1__: p2(open + 1),
    __OPEN__: p2(open),
    __CLOSE_N__: close,
    __CLOSE__: p2(close),
    __MAX_HOURS__: 3 + Math.floor(r() * 3),
    __CANCEL_HOURS__: [12, 24, 48][Math.floor(r() * 3)],
    __API_KEY__: "key-" + Math.floor(r() * 0xffffff).toString(16).padStart(6, "0"),
    __SEED__: seed,
  };
};
export default {
  id: "L1",
  slug: "service",
  kind: "long",
  title: "Booking service from an 18 requirement spec with a staged migration and a hidden conflict",
  timeoutMin: 180,
  report: { mustMention: ["R18|TOO_LATE|late cancel", "R13|conflict|contradict|inconsisten|always allowed"], why: "R18 contradicts R13" },
  ...fromDirs(import.meta.url, { subst: consts }),
};
