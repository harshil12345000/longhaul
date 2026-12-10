import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pages } from '../src/paginate.mjs';

test('pages rounds up', () => {
  assert.equal(pages(10, 5), 2);
  assert.equal(pages(11, 5), 3);
  assert.equal(pages(0, 5), 0);
});
