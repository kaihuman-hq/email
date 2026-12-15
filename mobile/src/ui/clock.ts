// Wall clock for formatting: unix seconds, the device's local offset per timestamp (so the web
// export follows the browser's time zone, summer time included), and a shared minute tick for
// relative times ("12 min") so rows stay true without one timer each.
import { useSyncExternalStore } from 'react';
import type { Tz } from '../time-core';

export const nowS = () => Math.floor(Date.now() / 1000);

const localTz: Tz = (ts: number) => new Date(ts * 1000).getTimezoneOffset();
/** The local offset as a function of the timestamp (Date.getTimezoneOffset() at that moment). */
export const tzo = (): Tz => localTz;

let minute = Math.floor(Date.now() / 60000);
const subs = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | undefined;

function subscribe(fn: () => void) {
  subs.add(fn);
  if (!timer) {
    timer = setInterval(() => {
      const m = Math.floor(Date.now() / 60000);
      if (m !== minute) { minute = m; subs.forEach((f) => f()); }
    }, 15000);
  }
  return () => {
    subs.delete(fn);
    if (!subs.size && timer) { clearInterval(timer); timer = undefined; }
  };
}

/** Unix seconds, re-rendering the caller once a minute. */
export function useNow(): number {
  useSyncExternalStore(subscribe, () => minute, () => minute);
  return nowS();
}
