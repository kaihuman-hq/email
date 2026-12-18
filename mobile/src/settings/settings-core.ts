// Settings options and typed prefs with defaults.
export type Option<T extends string | number = string> = readonly [value: T, label: string];

export const AFTER_SEND: readonly Option[] = [['stay', 'Stay on the thread'], ['done', 'Move to Done'], ['waiting', 'Move to Waiting']];
export const START: readonly Option[] = [
  ['today', 'Today'], ['needs-answer', 'Needs answer'], ['screener', 'Screener'], ['waiting', 'Waiting'],
  ['feed', 'Feed'], ['paper-trail', 'Records'], ['done', 'Done'],
];
export const UNDO_SECONDS: readonly number[] = [5, 10, 20, 30];
export const SCOPE: readonly Option[] = [['important', 'Mail that needs you'], ['all', 'All new mail']];

/** Inbox zero (F4 / F7): auto-archive unread Feed / Records after N days (0 = off), daily Sweep reminder. */
export const FEED_EXPIRE: readonly Option[] = [['0', 'Off'], ['3', 'After 3 days'], ['7', 'After 7 days'], ['14', 'After 14 days'], ['30', 'After 30 days']];
export const RECORDS_EXPIRE: readonly Option[] = [['0', 'Off'], ['30', 'After 30 days'], ['60', 'After 60 days'], ['90', 'After 90 days']];
export const SWEEP_AT: readonly Option[] = [['', 'Off'], ['08:00', '8:00'], ['09:00', '9:00'], ['12:00', '12:00'], ['17:00', '17:00'], ['20:00', '20:00']];

export interface PrefsView {
  after_send: string; start: string; undo_seconds: number;
  feed_expire_days: string; records_expire_days: string; sweep_at: string;
}

export function readPrefs(p: Record<string, unknown>): PrefsView {
  const pick = (list: readonly Option[], v: unknown, d: string) => (list.some(([k]) => k === v) ? (v as string) : d);
  return {
    after_send: pick(AFTER_SEND, p.after_send, 'stay'),
    start: pick(START, p.start, 'today'),
    undo_seconds: UNDO_SECONDS.includes(p.undo_seconds as number) ? (p.undo_seconds as number) : 10,
    feed_expire_days: pick(FEED_EXPIRE, String(p.feed_expire_days ?? 0), '0'),
    records_expire_days: pick(RECORDS_EXPIRE, String(p.records_expire_days ?? 0), '0'),
    sweep_at: pick(SWEEP_AT, typeof p.sweep_at === 'string' ? p.sweep_at : '', ''),
  };
}

export function valueLabel(list: readonly Option[], v: string): string {
  return list.find(([k]) => k === v)?.[1] ?? v;
}
