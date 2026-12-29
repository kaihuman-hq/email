// native-feel P1: `:has()` on the app's root elements, or one that watches the cursor, makes the
// browser restyle most of the page on small changes (a cursor move restyled ~820 elements, 26 ms
// at 4x CPU). Set a class where the state changes instead. Phone-only rules (max-width: 720px)
// are exempt: the desktop never matches them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

const dir = new URL('./', import.meta.url);
const files = [...readdirSync(dir).filter((f) => f.endsWith('.css')), ...readdirSync(new URL('calendar/', dir)).filter((f) => f.endsWith('.css')).map((f) => `calendar/${f}`)];
// The security pages are their own documents (no app shell): a child `:has()` on their root is cheap.
const ALLOW = new Set(['security.css: html:has(> .sec-body)']);
const ROOT = /(^|[\s,>(])(html|body|:root|#app|#main)(?=[.#:[\s]|$)[^\s,{]*:has\(/;

/** Selectors outside phone-only media blocks (brace depth tracking, enough for these files). */
function selectors(css: string): string[] {
  const out: string[] = [];
  const stack: boolean[] = [];
  let buf = '';
  for (const ch of css.replace(/\/\*[\s\S]*?\*\//g, '')) {
    if (ch === '{') {
      const head = buf.trim();
      const phone = /@media[^{]*max-width:\s*720px/.test(head) && !/min-width/.test(head);
      if (!head.startsWith('@') && !stack.includes(true)) out.push(head);
      stack.push(phone || (stack.at(-1) ?? false));
      buf = '';
    } else if (ch === '}') { stack.pop(); buf = ''; } else if (ch === ';') buf = ''; else buf += ch;
  }
  return out;
}

test('no :has() on the root elements or on the cursor (.selected) outside phone rules', () => {
  const bad: string[] = [];
  for (const f of files) {
    for (const s of selectors(readFileSync(new URL(f, dir), 'utf8'))) {
      for (const part of s.split(',')) {
        const at = `${f}: ${part.trim()}`;
        if ((ROOT.test(part.trim()) || /:has\([^)]*\.selected/.test(part)) && !ALLOW.has(at)) bad.push(at);
      }
    }
  }
  assert.deepEqual(bad, []);
});

// Kept views (`view-park.ts`): `#list` and `#threads` move between elements when a view is left and
// shown again. A rule on those ids would restyle the whole view on each move: select `.list-view` /
// `.threads` (`:is(.list-view, #list-view-x)` where the id's weight is needed).
test('no CSS rule selects the #list or #threads id', () => {
  const bad: string[] = [];
  for (const f of files) {
    const css = readFileSync(new URL(f, dir), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
    for (const m of css.matchAll(/#(list|threads)(?![\w-])/g)) bad.push(`${f}: ${css.slice(Math.max(0, m.index - 30), m.index + 12).trim()}`);
  }
  assert.deepEqual(bad, []);
});
