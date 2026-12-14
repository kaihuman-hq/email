// Settings options and typed prefs with defaults.
export type Option<T extends string | number = string> = readonly [value: T, label: string];

export const AFTER_SEND: readonly Option[] = [['stay', 'Stay on the thread'], ['done', 'Move to Done'], ['waiting', 'Move to Waiting']];
export const START: readonly Option[] = [
  ['today', 'Today'], ['needs-answer', 'Needs answer'], ['screener', 'Screener'], ['waiting', 'Waiting'],
  ['feed', 'Feed'], ['paper-trail', 'Records'], ['done', 'Done'],
];
export const UNDO_SECONDS: readonly number[] = [5, 10, 20, 30];
export const SCOPE: readonly Option[] = [['important', 'Mail that needs you'], ['all', 'All new mail']];

export interface PrefsView { after_send: string; start: string; undo_seconds: number }

export function readPrefs(p: Record<string, unknown>): PrefsView {
  const pick = (list: readonly Option[], v: unknown, d: string) => (list.some(([k]) => k === v) ? (v as string) : d);
  return {
    after_send: pick(AFTER_SEND, p.after_send, 'stay'),
    start: pick(START, p.start, 'today'),
    undo_seconds: UNDO_SECONDS.includes(p.undo_seconds as number) ? (p.undo_seconds as number) : 10,
  };
}

export function valueLabel(list: readonly Option[], v: string): string {
  return list.find(([k]) => k === v)?.[1] ?? v;
}
