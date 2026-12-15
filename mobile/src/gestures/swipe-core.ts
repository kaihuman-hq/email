// Pure rules of row and deck swipes. Port of web/src/swipe-core.ts (35% / flick), plus the phone's
// resistance, haptic crossing and park positions. Units: points and ms.

export type Axis = 'x' | 'y' | null;
export type Outcome = 'right' | 'left' | 'delete' | 'cancel' | 'scroll';

/** Movement before the gesture picks an axis (also the gesture handler's activeOffsetX / failOffsetY). */
export const LOCK_PX = 10;
/** Share of the width that commits on release. */
export const COMMIT = 0.35;
/** Share of the width that deletes on release (left, rows that offer Delete). */
export const DELETE_AT = 0.7;
/** A flick: at least this far ... */
export const FLICK_MIN_PX = 30;
/** ... and at least this fast (pt/ms; gesture handlers report pt/s, divide by 1000). */
export const FLICK_SPEED = 0.5;
/** Where a row rests while the Later sheet is open. */
export const PARK_X = -96;

export function axisLock(dx: number, dy: number, lock = LOCK_PX): Axis {
  'worklet';
  const ax = Math.abs(dx);
  const ay = Math.abs(dy);
  if (Math.max(ax, ay) < lock) return null;
  return ax > ay ? 'x' : 'y';
}

export interface Release { dx: number; dy?: number; vx: number; width: number; axis?: Axis; deep?: boolean }

/** What a released gesture does. `vx` = release speed in pt/ms (signed). A flick against the drag cancels. */
export function decide({ dx, dy = 0, vx, width, axis, deep }: Release): Outcome {
  'worklet';
  if (axis === 'y' || (axis === undefined && axisLock(dx, dy) === 'y')) return 'scroll';
  const ax = Math.abs(dx);
  if (dx !== 0 && vx !== 0 && Math.sign(vx) !== Math.sign(dx) && Math.abs(vx) > FLICK_SPEED) return 'cancel';
  if (deep && dx < 0 && width > 0 && ax >= DELETE_AT * width) return 'delete';
  const far = width > 0 && ax >= COMMIT * width;
  const flick = ax >= FLICK_MIN_PX && Math.abs(vx) > FLICK_SPEED && Math.sign(vx) === Math.sign(dx);
  if (!far && !flick) return 'cancel';
  return dx > 0 ? 'right' : 'left';
}

/** 0..1 of the way to the commit distance (drives the reveal). */
export function progress(dx: number, width: number): number {
  'worklet';
  return width > 0 ? Math.min(1, Math.abs(dx) / (COMMIT * width)) : 0;
}

/** 0..1 from the commit point to the delete point on the left (drives the red tint). */
export function deepProgress(dx: number, width: number): number {
  'worklet';
  if (width <= 0 || dx >= 0) return 0;
  const a = COMMIT * width;
  return Math.max(0, Math.min(1, (-dx - a) / ((DELETE_AT - COMMIT) * width)));
}

/** Past the commit point the row keeps following, but with a soft resistance (never stops dead). */
export function resist(dx: number, width: number): number {
  'worklet';
  const edge = COMMIT * width;
  const ax = Math.abs(dx);
  if (width <= 0 || ax <= edge) return dx;
  const over = ax - edge;
  const room = width - edge;
  return Math.sign(dx) * (edge + room * (1 - 1 / (over / room + 1)) );
}

/** Which side is armed now: 1 right, -1 left, 0 none. Haptic `selection` fires when this changes to non-zero. */
export function armed(dx: number, width: number, deep = false): -2 | -1 | 0 | 1 {
  'worklet';
  if (deep && width > 0 && dx <= -DELETE_AT * width) return -2;
  if (width <= 0 || Math.abs(dx) < COMMIT * width) return 0;
  return dx > 0 ? 1 : -1;
}

/** True when a haptic tick is due: the armed side changed to a side not yet ticked this gesture. */
export function tickDue(prev: -2 | -1 | 0 | 1, next: -2 | -1 | 0 | 1): boolean {
  'worklet';
  return next !== 0 && next !== prev;
}

/** Deck card tilt: degrees for a horizontal offset (max 9 deg, calm). */
export function tilt(dx: number, width: number): number {
  'worklet';
  if (width <= 0) return 0;
  const t = Math.max(-1, Math.min(1, dx / width));
  return t * 9;
}
