import { test } from 'node:test';
import assert from 'node:assert/strict';
import { BRANDS, brandFor, brandBySlug, initials, hueOf } from './services-core.ts';

test('brand by sender domain, subdomains included', () => {
  assert.equal(brandFor('notifications@github.com')?.name, 'GitHub');
  assert.equal(brandFor('noreply@mail.github.com')?.name, 'GitHub');
  assert.equal(brandFor('versand@amazon.de')?.name, 'Amazon');
  assert.equal(brandFor('Info@Comdirect.de')?.name, 'comdirect');
  assert.equal(brandFor('x@notgithub.com'), undefined);
  assert.equal(brandFor('maya@example.com'), undefined);
});

test('brand by slug (server tile.svc), falls back to the address', () => {
  assert.equal(brandBySlug('github')?.glyph, 'gh');
  assert.equal(brandBySlug('nope'), undefined);
  assert.equal(brandFor('x@unknown.example', 'stripe')?.name, 'Stripe');
});

test('banks without a mark keep their monogram and colours', () => {
  const b = brandFor('service@traderepublic.com');
  assert.deepEqual([b?.glyph, b?.bg, b?.fg], ['TR', '#111', '#fff']);
});

test('initials of a person', () => {
  assert.equal(initials('Maya Chen', 'maya@x.example'), 'MC');
  assert.equal(initials('maya', 'maya@x.example'), 'M');
  assert.equal(initials('', 'dana.kim@x.example'), 'DK');
  assert.equal(initials('"Ørsted, Anna"', ''), 'ØA');
  assert.equal(initials('', ''), '?');
});

test('hue is stable per address and in range', () => {
  assert.equal(hueOf('maya@x.example'), hueOf('MAYA@x.example'));
  const h = hueOf('dana@x.example');
  assert.ok(h >= 0 && h < 360);
});

test('crates.io mail gets the Rust mark; every slug has a logo file', async () => {
  assert.equal(brandFor('noreply@crates.io')?.slug, 'rust');
  const { existsSync } = await import('node:fs');
  for (const b of BRANDS) {
    if (b.slug) assert.ok(existsSync(new URL(`../../../web/src/logos/${b.slug}.svg`, import.meta.url)), b.slug);
  }
});
