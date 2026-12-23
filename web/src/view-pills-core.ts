// View pills in the list head (brand desktop "View pills", as mobile ViewStrip): one pill per mail
// container of the sidebar; shown only while one of them is the current list.

export interface PillLink {
  url: string;
  label: string;
  /** Count text of the sidebar link ('' when none). */
  n: string;
  unread: boolean;
  current: boolean;
}

export interface Pill extends PillLink {
  /** Lime dot: an inactive pill with unread mail. */
  dot: boolean;
}

/** Pills for the current container list, or null when the list is no container (Today, search, labels …). */
export function pills(links: PillLink[]): Pill[] | null {
  if (!links.some((l) => l.current)) return null;
  return links.map((l) => ({ ...l, dot: l.unread && !l.current }));
}

/** Stable key of a pill set, so an unchanged strip is not rebuilt on every swap. */
export const pillsKey = (p: Pill[]): string => p.map((x) => `${x.url}|${x.n}|${+x.unread}|${+x.current}`).join(';');
