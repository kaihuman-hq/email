// Face ID lock policy. Pure.
export const GRACE_MS = 30_000;

export interface LockState { enabled: boolean; backgroundedAt: number | null; locked: boolean }

/** Call when the app goes to the background. */
export function onBackground(s: LockState, now: number): LockState {
  return s.locked ? s : { ...s, backgroundedAt: now };
}

/** Call when the app comes to the foreground: locks when away longer than the grace. */
export function onForeground(s: LockState, now: number, grace = GRACE_MS): LockState {
  if (!s.enabled) return { ...s, locked: false, backgroundedAt: null };
  const away = s.backgroundedAt === null ? 0 : now - s.backgroundedAt;
  return { ...s, locked: s.locked || away >= grace, backgroundedAt: null };
}

/** Cold start with the lock on: locked until unlocked. */
export function initial(enabled: boolean): LockState {
  return { enabled, backgroundedAt: null, locked: enabled };
}

export function unlocked(s: LockState): LockState { return { ...s, locked: false }; }

/** A tapped notification waits behind the lock; this is the route to open after unlock. */
export function pendingRoute(s: LockState, route: string | null): { now: string | null; later: string | null } {
  return s.locked ? { now: null, later: route } : { now: route, later: null };
}
