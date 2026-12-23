// Overview Feed | Records card (`web/overview.rs` TABS): which tab shows. Pure, tested.

/** The tab to show: the remembered one when the card has it, else the first. */
export const pickTab = (keys: string[], stored: string | null): string =>
  (stored && keys.includes(stored) ? stored : keys[0]) ?? '';

/** The next tab after `cur` (wraps). */
export const otherTab = (keys: string[], cur: string): string =>
  keys[(keys.indexOf(cur) + 1) % keys.length] ?? cur;
