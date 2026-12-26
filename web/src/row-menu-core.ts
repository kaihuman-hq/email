// Pure rules of the row ⋯ menu (row-menu.ts).

export interface MenuRow {
  /** A stack head: actions apply to the whole stack. */
  head: boolean;
  /** Container of the row (`done`, `waiting`, `todo`, …). */
  container: string;
  unread: boolean;
  /** Opened by a right click: the row's own buttons (Done, Delete, Move) come first. */
  ctx?: boolean;
}

/** Which items show (`on`), show disabled (`off`) or stay hidden (absent), by `data-act`. */
export function menuItems(r: MenuRow): Record<string, 'on' | 'off'> {
  const out: Record<string, 'on' | 'off'> = {
    waiting: r.container === 'waiting' ? 'off' : 'on',
    label: 'on',
    more: 'on',
  };
  if (r.ctx) {
    out.done = r.container === 'done' ? 'off' : 'on';
    out.trash = 'on';
    out.move = 'on';
  }
  if (r.head) {
    // Stacks: the API moves / labels / reads them as a whole; To do, Delete in, spam and unread are per thread.
    out.read = 'on';
    return out;
  }
  out.todo = 'on';
  out['delete-in'] = 'on';
  out[r.unread ? 'mark-read' : 'mark-unread'] = 'on';
  out.spam = 'on';
  return out;
}

/** Arrow / Home / End navigation over `n` items from index `at` (-1 = none focused); -1 = not a nav key. */
export function nextItem(key: string, at: number, n: number): number {
  if (!n) return -1;
  switch (key) {
    case 'ArrowDown': return at < 0 ? 0 : (at + 1) % n;
    case 'ArrowUp': return at < 0 ? n - 1 : (at - 1 + n) % n;
    case 'Home': return 0;
    case 'End': return n - 1;
    default: return -1;
  }
}
