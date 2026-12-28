// Kept views (`view-park.ts`): which list views stay in the page when left, and how many.

/** Kept views at most; the one left longest ago goes first. */
export const KEEP_MAX = 4;

/** Thread lists and the Overview: the views `g` keys switch between all day. */
export const keepable = (url: string): boolean => /^\/(containers\/(?!screener)|view\/|overview|today)/.test(url);

/** A view fetched ahead (`view-prefetch.ts`) is built into a kept element when it can be kept,
 * is not on screen and has none yet. */
export const toBuild = (url: string, now: string, kept: { has(u: string): boolean }): boolean =>
  keepable(url) && url !== now && !kept.has(url);
