// Kept views (native-feel): `main.ts` asks these before it paints a list view. `view-park.ts`
// (late chunk) fills them in; until it is loaded, every view is built from HTML as before.
export const views = {
  /** URL of the view on screen (or being opened), kept up to date by `main.ts`. */
  now: '',
  /** Bring back the kept element of `url` as `#list`: the HTML it shows ('' when not known), or
   *  null when there is none. An answer equal to that HTML needs no morph. */
  take: (_from: string, _url: string): string | null => null,
  /** Keep the current `#list` as the view `from` and put an empty `#list` in its place; returns it. */
  leave: (_from: string): HTMLElement | null => null,
  /** Build a view fetched ahead into a kept element, so its first visit shows at once too. */
  build: (_url: string, _html: string): void => undefined,
};
