import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatDate } from '../src/dates.mjs';

test('formatDate gives YYYY-MM-DD in UTC', () => {
  assert.equal(formatDate(new Date(Date.UTC(2026, 0, 5))), '2026-01-05');
});
