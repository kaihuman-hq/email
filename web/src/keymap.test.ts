import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { HINTS, KEYMAP, alternatives, keyOf } from './keymap.ts';

const src = (f: string): string => readFileSync(new URL(`./${f}`, import.meta.url), 'utf8');
const strip = (s: string): string => s.replace(/\/\/[^\n]*/g, '');

// Every alternative of every entry, as a chord string ('g x'), by context.
const all = new Set<string>();
for (const e of KEYMAP) for (const a of alternatives(e.keys)) all.add(a.join(' '));

test('no duplicate key within one context', () => {
  const seen = new Map<string, string>();
  for (const e of KEYMAP) {
    for (const a of alternatives(e.keys)) {
      const id = `${e.when}:${a.join(' ')}`;
      assert.ok(!seen.has(id), `duplicate ${id} (${seen.get(id)} / ${e.label})`);
      seen.set(id, e.label);
    }
  }
});

test('hint bar keys exist in the table', () => {
  for (const h of HINTS) {
    if (h === 'spacer') continue;
    for (const a of alternatives(h.keys)) assert.ok(all.has(a.join(' ')), `hint ${h.keys} missing`);
  }
});

test('every GOTO key is a `g <k>` entry', () => {
  const m = /export const GOTO[^=]*=\s*\{([^}]*)\}/.exec(src('islands/actions.ts'));
  assert.ok(m, 'GOTO not found');
  const keys = [...m[1]!.matchAll(/(?:^|[\s,])(\w+|'[^']+'):\s*'\//g)].map((x) => x[1]!.replace(/'/g, ''));
  assert.ok(keys.length >= 10);
  for (const key of keys) assert.ok(all.has(`g ${key}`), `g ${key} missing from KEYMAP`);
});

// Key names of the handlers -> table notation. Only what differs from the plain character.
const NAMED: Record<string, string> = {
  ' ': 'Space', Enter: 'Enter', Escape: 'Esc', Delete: 'Del', ArrowDown: '↓', ArrowUp: '↑', ArrowLeft: '←', ArrowRight: '→',
  '\\\\': '\\', // `case '\\':` (source text) = the backslash key
};
// Not shortcuts of their own: modifier presses, Backspace (calendar-only), and chord starters that
// are checked as `g ...` / `* ...` below.
const IGNORE = new Set(['Shift', 'g', '*']);

function covered(key: string): boolean {
  if (IGNORE.has(key)) return true;
  const shown = NAMED[key] ?? (/^[A-Z]$/.test(key) ? `Shift ${key}` : key);
  return all.has(shown);
}

function labels(text: string): string[] {
  const t = strip(text);
  return [...t.matchAll(/case '(.+?)':/g), ...t.matchAll(/e\.key === '(.+?)'/g)].map((m) => m[1]!);
}

test('every key handled in the key sources is in the table', () => {
  let keysTs = src('islands/keys.ts');
  // The chord blocks (g ..., * ...) hold plain letters that only mean something after the prefix.
  const goStart = keysTs.indexOf('if (goto && Date.now()');
  const goEnd = keysTs.indexOf('const url = GOTO[e.key]');
  const starStart = keysTs.indexOf('if (star && Date.now()');
  const starEnd = keysTs.indexOf('// Shift+↓/↑');
  assert.ok(goStart > 0 && goEnd > goStart && starStart > 0 && starEnd > starStart, 'chord blocks moved');
  const goBlock = keysTs.slice(goStart, goEnd);
  const starBlock = keysTs.slice(starStart, starEnd);
  keysTs = keysTs.slice(0, goStart) + keysTs.slice(goEnd, starStart) + keysTs.slice(starEnd);

  for (const k of labels(goBlock)) assert.ok(all.has(`g ${k}`), `g ${k} missing from KEYMAP`);
  for (const k of labels(starBlock)) assert.ok(all.has(`* ${k}`), `* ${k} missing from KEYMAP`);

  const missing: string[] = [];
  for (const f of ['islands/keys.ts', 'fold.ts', 'more.ts', 'zen.ts', 'islands/composer.ts']) {
    const text = f === 'islands/keys.ts' ? keysTs : src(f);
    for (const k of labels(text)) if (!covered(k)) missing.push(`${f}: ${k}`);
  }
  assert.deepEqual(missing, []);
});

test('filter chords are `f <k>` entries', () => {
  const m = /const CHORD[^=]*=\s*\{([^}]*)\}/.exec(src('filters.ts'));
  assert.ok(m, 'CHORD not found');
  const keys = [...m[1]!.matchAll(/(?:^|[\s,])(\w+|'[^']+'):\s*'/g)].map((x) => x[1]!.replace(/'/g, ''));
  assert.ok(keys.length >= 10);
  for (const key of keys) assert.ok(all.has(`f ${key}`), `f ${key} missing from KEYMAP`);
});

test('z undoes a send while its toast counts down, else the list undo; f g is listed', () => {
  const z = KEYMAP.find((x) => x.keys === 'z' && x.when === 'any');
  assert.ok(z && /undo send/i.test(z.label) && /move/.test(z.label));
  assert.match(src('islands/keys.ts'), /case 'z': if \(!undoLastSend\(\)\) undo\(\)/);
  assert.ok(KEYMAP.some((x) => x.keys === 'f g' && x.when === 'search'));
});

test('Esc closes an inline reply form before the reader, also with focus outside the form', () => {
  const k = src('islands/keys.ts');
  assert.ok(k.indexOf("escStep(!!inlineReply(), reading()) === 'form'") < k.indexOf('else if (reading()) closeReader()'));
  assert.match(k, /#reply-slot > #compose\.inline/);
});

test('palette key hints are alternatives in the table (no ⇧, no bare capitals, no per-sort chord)', () => {
  const pal = strip(src('islands/palette.tsx'));
  const hints = [...pal.matchAll(/\bkey: '([^']+)'/g)].map((m) => m[1]!).filter((h) => h !== '✓');
  assert.ok(hints.length > 40);
  const bad = hints.filter((h) => !all.has(h));
  assert.deepEqual(bad, []);
  assert.doesNotMatch(pal, /Sort results[^\n]*key: 'f s'/); // `f s` cycles the sort; no single entry owns it
});

test('palette ids are table ids and their hint is the table row', () => {
  const pal = strip(src('islands/palette.tsx'));
  const ids = [...pal.matchAll(/\bid: '([^']+)'/g)].map((m) => m[1]!);
  assert.ok(ids.length >= 10);
  assert.equal(new Set(KEYMAP.map((r) => r.id)).size, KEYMAP.length, 'ids are unique');
  for (const id of ids) {
    const row = KEYMAP.find((r) => r.id === id);
    assert.ok(row, `palette id ${id} not in keymap.json`);
    assert.equal(keyOf(id), row.keys);
  }
});
