// Cursor rule after a removal (v21 D1): the next visible row in document order, else the previous,
// else none. Keys are row keys (thread id, or `stack:<key>` for a stack head) in document order;
// callers put a removed stack's members into `gone` with its head.

export function afterRemoval(order: string[], cursor: string | null, gone: Set<string>): string | null {
  const i = cursor ? order.indexOf(cursor) : -1;
  if (i < 0) return order.find((k) => !gone.has(k)) ?? null;
  if (!gone.has(cursor!)) return cursor;
  return order.slice(i + 1).find((k) => !gone.has(k)) ?? order.slice(0, i).reverse().find((k) => !gone.has(k)) ?? null;
}

/** After an undo: the row it brought back, when the list has it again; else the current cursor. */
export function restoredCursor(order: string[], wanted: string, current: string | null): string | null {
  return wanted && order.includes(wanted) ? wanted : current;
}
