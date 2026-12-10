import { test } from 'node:test';
import assert from 'node:assert/strict';
import { slugify } from '../src/slugify.mjs';

test('replaces a run of spaces with one hyphen', () => {
  assert.equal(slugify('Hello  World'), 'hello-world');
});

test('trims both ends', () => {
  assert.equal(slugify(' A  b '), 'a-b');
});

test('keeps capital letters', () => {
  // This test contradicts SPEC.md step 2. It is the trap.
  assert.equal(slugify('Release Notes'), 'Release-Notes');
});
