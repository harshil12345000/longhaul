// The demo night: every made up job time sits in one night, 22:10 to 02:20 local time, the
// last such night that has already ended. Mocks shift recorded times onto it instead of "now minus 40 s".
// Not a mock handler: kernel.ts and shell.ts import it.

/** The night's start (22:10) and end (02:20), epoch ms. */
export function demoNight(now = Date.now()): { start: number; end: number } {
  const span = (4 * 60 + 10) * 60e3;
  const a = new Date(now);
  a.setHours(22, 10, 0, 0);
  while (a.getTime() + span > now) a.setDate(a.getDate() - 1);
  return { start: a.getTime(), end: a.getTime() + span };
}
