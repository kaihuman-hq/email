// v20 WP-C: last HTML per list URL (10 entries since v22, memory only). A view change paints the copy at
// once, then the normal request morphs it (`main.ts`). Never used for search.
import { HtmlCache } from './thread-cache.ts';

export const lists = new HtmlCache(10, Infinity);
/** Thread lists and Today (keyed by the full URL, `?tzo=` included); search changes per query;
 *  calendar and zero paint themselves. fix2: zen and categories (first page only; tails are not lists). */
export const cacheable = (url: string): boolean => /^\/(containers\/|view\/|overview|today|home|dev)/.test(url) || /^\/(zen|categories)$/.test(url);
/** URL of the list on screen (set by `main.ts`); its copy is dropped after an own action. */
export const shown = { url: '' };
