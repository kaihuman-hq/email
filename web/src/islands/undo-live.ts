// Undo of each send toast still counting down, newest last (v22 WP-C: `z` right after a send). Own
// module (fix2) so `keys.ts` does not pull the toast island (and solid-js) into app.js.
export const live: Array<() => void> = [];

/** Cancels the newest send whose countdown still runs; false when there is none (then `z` is the
 * list undo). */
export function undoLastSend(): boolean {
  const u = live.pop();
  if (!u) return false;
  u();
  return true;
}
