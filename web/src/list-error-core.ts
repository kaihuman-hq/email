// Which failed list loads may replace the rows on screen (pure; used by `main.ts::loadFailed`).

/** View identity of a list URL: without the `limit` (rows loaded) / `tzo` a refresh adds itself. */
export const viewKey = (url: string): string => url.replace(/([?&])(?:limit|tzo)=[^&]*&?/g, '$1').replace(/[?&]$/, '');

/** Same view (a refresh of what is shown) despite added `limit` / `tzo`. */
export const sameView = (a: string, b: string): boolean => !!a && viewKey(a) === viewKey(b);

/** A failed GET into `#list` shows the error block only for a view change; a refresh of the view
 * on screen (or of the copy painted from the cache) keeps the painted rows. */
export const keepRows = (o: { url: string; shown: string; painted: string }): boolean =>
  sameView(o.url, o.shown) || sameView(o.url, o.painted);
