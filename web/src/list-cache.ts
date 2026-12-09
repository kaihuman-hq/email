// v20 WP-C: last HTML per list URL (10 entries since v22, memory only). A view change paints the copy at
// once, then the normal request morphs it (`main.ts`). Never used for search.
import { HtmlCache } from './thread-cache.ts';

export const lists = new HtmlCache(10, Infinity);
/** Thread lists and Today (keyed by the full URL, `?tzo=` included); search changes per query;
 *  calendar, zero and categories paint themselves. */
export const cacheable = (url: string): boolean => /^\/(containers\/|view\/|overview|today|dev)/.test(url);
/** URL of the list on screen (set by `main.ts`); its copy is dropped after an own action. */
export const shown = { url: '' };
