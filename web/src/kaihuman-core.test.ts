import { test } from 'node:test';
import assert from 'node:assert/strict';
import { todoLink } from './kaihuman-core.ts';

test('fragment carries encoded text and url', () => {
  const u = todoLink('https://app.kaihuman.com/', ' Re: Invoice  #7 & more\n', 'https://mail.kaihuman.com/threads/42');
  assert.equal(u, 'https://app.kaihuman.com/quick-todo#text=Re%3A%20Invoice%20%237%20%26%20more&url=https%3A%2F%2Fmail.kaihuman.com%2Fthreads%2F42');
  assert.ok(!u.includes('?'));
});

test('default app url, empty subject, non-http url dropped, text capped', () => {
  assert.equal(todoLink('', '', 'javascript:alert(1)'), 'https://app.kaihuman.com/quick-todo');
  assert.equal(todoLink('http://localhost:3000', 'x', 'ftp://h/1'), 'http://localhost:3000/quick-todo#text=x');
  const long = todoLink('', 'a'.repeat(900), '');
  assert.equal(decodeURIComponent(long.split('text=')[1]!).length, 500);
});
