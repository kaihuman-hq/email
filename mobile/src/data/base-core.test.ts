import { test } from 'node:test';
import assert from 'node:assert/strict';
import { normalizeBase } from './base-core.ts';

test('normalizeBase', () => {
  assert.equal(normalizeBase('mail.example.com'), 'https://mail.example.com');
  assert.equal(normalizeBase('  https://mail.example.com/// '), 'https://mail.example.com');
  assert.equal(normalizeBase('localhost:8080'), 'http://localhost:8080');
  assert.equal(normalizeBase('127.0.0.1:8099/'), 'http://127.0.0.1:8099');
  assert.equal(normalizeBase('http://localhost:3000'), 'http://localhost:3000');
  assert.equal(normalizeBase('https://localhost'), 'https://localhost');
  assert.throws(() => normalizeBase('http://mail.example.com'));
  assert.throws(() => normalizeBase('   '));
});
