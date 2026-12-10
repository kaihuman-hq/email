import { test } from 'node:test';
import assert from 'node:assert/strict';
import { unblockImages, type DocLike, type ElLike } from './images.ts';

// Node has no DOMParser: a tiny stand-in that models just the attributes of <img> and the CSP <meta>.
class El implements ElLike {
  attrs: Map<string, string>;
  constructor(attrs: Map<string, string>) { this.attrs = attrs; }
  getAttribute(n: string) { return this.attrs.get(n) ?? null; }
  setAttribute(n: string, v: string) { this.attrs.set(n, v); }
  removeAttribute(n: string) { this.attrs.delete(n); }
}
const parse = (html: string): DocLike => {
  const imgs: El[] = [];
  const meta = new El(new Map());
  const out = html.replace(/<(img|meta)\b((?:\s+[\w-]+="[^"]*")*)\s*>/g, (_m, tag: string, a: string) => {
    const attrs = new Map<string, string>([...a.matchAll(/([\w-]+)="([^"]*)"/g)].map((m) => [m[1]!, m[2]!]));
    const el = tag === 'img' ? new El(attrs) : meta;
    if (tag === 'img') imgs.push(el);
    else meta.attrs = attrs;
    return `\u0000${tag}${imgs.length - 1}\u0000`;
  });
  return {
    querySelectorAll: () => imgs,
    querySelector: () => (meta.attrs.size ? meta : null),
    serialize: () =>
      out.replace(/\u0000(img|meta)(-?\d+)\u0000/g, (_m, tag: string, i: string) => {
        const el = tag === 'img' ? imgs[Number(i)]! : meta;
        return `<${tag}${[...el.attrs].map(([k, v]) => ` ${k}="${v}"`).join('')}>`;
      }),
  };
};

const CSP = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: 'self'; style-src 'unsafe-inline'">`;

test('moves https data-src into src, leaves alt text alone, relaxes the CSP', () => {
  const doc = `${CSP}<img alt="a src=b" src="data:image/gif;base64,AA" data-src="https://t.x/p.gif">`;
  const next = unblockImages(doc, parse);
  assert.match(next, /alt="a src=b"/);
  assert.match(next, /src="https:\/\/t\.x\/p\.gif"/);
  assert.doesNotMatch(next, /data-src/);
  assert.match(next, /img-src data: 'self' https:;/);
});

test('refuses non-https data-src', () => {
  const next = unblockImages(`${CSP}<img src="data:image/gif;base64,AA" data-src="javascript:x"><img data-src="http://a.b/c.png">`, parse);
  assert.doesNotMatch(next, /javascript/);
  assert.doesNotMatch(next, /http:\/\//);
  assert.match(next, /img-src data: 'self' https:;/);
});
