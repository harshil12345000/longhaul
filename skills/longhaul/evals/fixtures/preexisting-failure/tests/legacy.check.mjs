import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatPrice } from '../src/format.mjs';

test('formatPrice shows two decimals (already failing before this task)', () => {
  assert.equal(formatPrice(5), '$5.00');
});
