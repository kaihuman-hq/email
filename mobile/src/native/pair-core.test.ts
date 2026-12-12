import { test } from 'node:test';
import assert from 'node:assert/strict';
import { normaliseBaseUrl, normaliseCode, parseManual, parseQr } from './pair-core.ts';

test('QR payload base#code', () => {
  assert.deepEqual(parseQr('https://mail.example.com#abcd1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.deepEqual(parseQr('https://mail.example.com/#ABCD-1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
});
test('QR rejects junk', () => {
  for (const t of ['', 'https://x.example', 'https://x.example#short', 'javascript:alert(1)#ABCD1234', 'ftp://x.example#ABCD1234', 'http://evil.example#ABCD1234', 'https://u:p@x.example#ABCD1234'])
    assert.equal(parseQr(t), null, t);
});
test('address normalising', () => {
  assert.equal(normaliseBaseUrl(' mail.example.com/ '), 'https://mail.example.com');
  assert.equal(normaliseBaseUrl('https://mail.example.com/app/'), 'https://mail.example.com/app');
  assert.equal(normaliseBaseUrl('localhost:8080'), 'http://localhost:8080');
  assert.equal(normaliseBaseUrl('192.168.1.5:3000'), 'http://192.168.1.5:3000');
  assert.equal(normaliseBaseUrl('http://mail.example.com'), null);
  assert.equal(normaliseBaseUrl(''), null);
});
test('code normalising', () => {
  assert.equal(normaliseCode('ab cd-12 34'), 'ABCD1234');
  assert.equal(normaliseCode('ABC'), null);
  assert.equal(normaliseCode('ABCD12345'), null);
});
test('manual', () => {
  assert.deepEqual(parseManual('mail.example.com', 'abcd 1234'), { baseUrl: 'https://mail.example.com', code: 'ABCD1234' });
  assert.equal(parseManual('mail.example.com', 'x'), null);
});
test('cleartext only for real private IPs / localhost', () => {
  for (const h of ['http://10.evil.com', 'http://localhost.evil.com', 'http://192.168.attacker.net', 'http://127.0.0.1.evil.com', 'http://300.1.1.1'])
    assert.equal(normaliseBaseUrl(h), null, h);
  assert.equal(normaliseBaseUrl('http://172.20.0.5:80'), 'http://172.20.0.5');
  assert.equal(normaliseBaseUrl('10.evil.com'), 'https://10.evil.com');
});
