// v21 WP-D: pure rules of the row swipe on touch (`touch.ts` does the DOM).
// Right = Done, left = snooze; past 35% of the row width or a fast flick; vertical first = scroll.

export type Axis = 'x' | 'y' | null;
export type Outcome = 'done' | 'snooze' | 'cancel' | 'scroll';

/** Movement (px) before the gesture picks an axis. */
export const LOCK_PX = 10;
/** Share of the row width that commits the swipe on release. */
export const COMMIT = 0.35;
/** A flick: at least this far (px) ... */
export const FLICK_MIN_PX = 30;
/** ... and at least this fast on average (px/ms). */
export const FLICK_SPEED = 0.5;

/** The axis of a gesture so far: `null` until it moved `lock` px; a tie scrolls. */
export function axisLock(dx: number, dy: number, lock = LOCK_PX): Axis {
  const ax = Math.abs(dx);
  const ay = Math.abs(dy);
  if (Math.max(ax, ay) < lock) return null;
  return ax > ay ? 'x' : 'y';
}

export interface Release { dx: number; dy: number; dt: number; width: number; axis?: Axis }

/** What a released gesture does. */
export function decide({ dx, dy, dt, width, axis }: Release): Outcome {
  if (axis === 'y' || (axis === undefined && axisLock(dx, dy) === 'y')) return 'scroll';
  const ax = Math.abs(dx);
  const far = width > 0 && ax >= COMMIT * width;
  const flick = ax >= FLICK_MIN_PX && ax / Math.max(dt, 1) > FLICK_SPEED;
  if (!far && !flick) return 'cancel';
  return dx > 0 ? 'done' : 'snooze';
}

export interface RowInfo { thrid: string; screener?: boolean; stackHead?: boolean; picking?: boolean }

/** Rows a swipe may act on: a thread row, not in the Screener, not a stack head, no selection running. */
export const eligible = (r: RowInfo): boolean => !!r.thrid && !r.screener && !r.stackHead && !r.picking;

/** 0..1 of the way to the commit distance (drives the reveal). */
export const progress = (dx: number, width: number): number =>
  width > 0 ? Math.min(1, Math.abs(dx) / (COMMIT * width)) : 0;
