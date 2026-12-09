// List paging (v23 WP-A): pure URL and offset rules, tested in more-core.test.ts.

const split = (path: string): [string, string[]] => {
  const i = path.indexOf('?');
  return i < 0 ? [path, []] : [path.slice(0, i), path.slice(i + 1).split('&').filter(Boolean)];
};
const join = (p: string, q: string[]): string => (q.length ? `${p}?${q.join('&')}` : p);

/** `path` with exactly one `limit=n` (a refresh after paging used to send `limit` twice: 400);
 * `n <= 0` drops it. */
export function withLimit(path: string, n: number): string {
  const [p, q] = split(path);
  const rest = q.filter((kv) => !kv.startsWith('limit='));
  return join(p, n > 0 ? [...rest, `limit=${n}`] : rest);
}

/** `offset=n` in a path, or null. */
export function offsetOf(path: string): number | null {
  const m = /[?&]offset=(\d+)/.exec(path);
  return m ? Number(m[1]) : null;
}

/** `path` with its `offset` replaced (in place, order kept). */
export function withOffset(path: string, n: number): string {
  const [p, q] = split(path);
  return join(p, q.map((kv) => (kv.startsWith('offset=') ? `offset=${n}` : kv)));
}

/** Offset to ask for: rows removed by own actions since the last refresh are gone on the server too. */
export const nextOffset = (loaded: number, removed: number): number => Math.max(0, loaded - removed);
