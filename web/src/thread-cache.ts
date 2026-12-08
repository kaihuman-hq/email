// v20 WP-C: small LRU of HTML fragments with a TTL (pure; `prefetch.ts` and `list-cache.ts` use it).
interface Entry { html: string; at: number }

export class HtmlCache {
  private m = new Map<string, Entry>();
  private cap: number;
  private ttl: number;
  constructor(cap: number, ttl: number) { this.cap = cap; this.ttl = ttl; }
  get size(): number { return this.m.size; }
  /** Fresh copy (also marks it most recently used), else `undefined` (an expired one is dropped). */
  get(key: string, now = Date.now()): string | undefined {
    const e = this.m.get(key);
    if (!e) return undefined;
    if (now - e.at >= this.ttl) { this.m.delete(key); return undefined; }
    this.m.delete(key);
    this.m.set(key, e);
    return e.html;
  }
  has(key: string, now = Date.now()): boolean {
    const e = this.m.get(key);
    return !!e && now - e.at < this.ttl;
  }
  put(key: string, html: string, now = Date.now()): void {
    this.m.delete(key);
    this.m.set(key, { html, at: now });
    while (this.m.size > this.cap) this.m.delete(this.m.keys().next().value as string);
  }
  drop(key: string): void { this.m.delete(key); }
  clear(): void { this.m.clear(); }
}

/** Thread fragments: 8 entries, 60 s (D3). Dropped on an SSE event or an own action for the id. */
export const threads = new HtmlCache(8, 60_000);

/** Thread id of a `/threads/{id}…` URL, else `null`. */
export const threadIdOf = (url: string): string | null => /^\/threads\/(\d+)(?:[/?]|$)/.exec(url)?.[1] ?? null;
