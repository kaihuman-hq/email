// Message fold (v20 D4), pure: which messages of a thread render folded and how the message
// cursor moves. Mirrors `templates::fold_flags` on the server (which renders the markup).

/** Threads of at least this many messages fold their read messages. */
export const FOLD_MIN = 4;

export interface Msg {
  unread: boolean;
}

/** Folded: only in long threads, never the last message and never an unread one. */
export function foldFlags(msgs: Msg[]): boolean[] {
  const n = msgs.length;
  return msgs.map((m, i) => n >= FOLD_MIN && i < n - 1 && !m.unread);
}

/** `J` / `K`: the cursor one message further, clamped. No cursor yet starts at the last message. */
export function stepCursor(cur: number, n: number, d: 1 | -1): number {
  if (n <= 0) return -1;
  const from = cur < 0 || cur >= n ? n - 1 : cur;
  return Math.min(n - 1, Math.max(0, from + d));
}
