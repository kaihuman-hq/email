// Lint-like check: every Close / Cancel goes through src/nav/back.ts (goBack), never a bare router.back().
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));

function walk(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(ts|tsx)$/.test(name) && !/\.test\.ts$/.test(name)) out.push(p);
  }
  return out;
}

test('router.back( only in src/nav/back.ts', () => {
  const files = [...walk(join(root, 'app')), ...walk(join(root, 'src'))];
  assert.ok(files.length > 20, `found ${files.length} files`);
  const hits = files.filter((f) => readFileSync(f, 'utf8').includes('router.back(')).map((f) => relative(root, f));
  assert.deepEqual(hits, ['src/nav/back.ts']);
});
