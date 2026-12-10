// Progress system, pure part (tested in progress-core.test.ts). Browser part: progress.ts.

/** The top bar shows only for work that runs longer than this (no flicker on fast requests). */
export const SHOW_AFTER = 250;
/** Once shown it stays at least this long. */
export const MIN_SHOW = 300;

/** Ref-counted activity meter for the top bar. Times are passed in (ms). */
export class Meter {
  n = 0;
  shownAt = -1;
  /** Returns the delay after which the bar should show, or -1 when nothing changes. */
  begin(): number {
    this.n++;
    return this.n === 1 && this.shownAt < 0 ? SHOW_AFTER : -1;
  }
  show(now: number): boolean {
    if (this.n === 0 || this.shownAt >= 0) return false;
    this.shownAt = now;
    return true;
  }
  /** Returns -1 while work is still running, else the delay until the bar hides (0 = at once). */
  end(now: number): number {
    if (this.n === 0) return -1;
    this.n--;
    if (this.n > 0) return -1;
    if (this.shownAt < 0) return 0;
    return Math.max(0, MIN_SHOW - (now - this.shownAt));
  }
  /** The hide timer fired: hide only when nothing started meanwhile. */
  hide(): boolean {
    if (this.n > 0) return false;
    const was = this.shownAt >= 0;
    this.shownAt = -1;
    return was;
  }
}

const ING: Record<string, string> = {
  send: 'Sending', save: 'Saving', delete: 'Deleting', export: 'Exporting', retry: 'Retrying',
  search: 'Searching', move: 'Moving', apply: 'Applying', connect: 'Connecting', remove: 'Removing',
};

/** Busy label of a control: `data-busy-label` wins, else "Send" -> "Sending…", else null (keep). */
export function busyText(label: string, explicit?: string | null): string | null {
  if (explicit) return explicit;
  const t = label.trim();
  const m = /^(\w+)(.*)$/.exec(t);
  if (!m) return null;
  const ing = ING[m[1]!.toLowerCase()];
  return ing ? `${ing}${m[2]}…` : null;
}

/** "Waiting for uploads (2 of 3)…" style step line. */
export function stepText(text: string, n?: number, of?: number): string {
  const base = text.replace(/…$/, '');
  return n !== undefined && of !== undefined && of > 1 ? `${base} (${n} of ${of})…` : `${base}…`;
}

/** The compose Send stage: uploads first, then the send itself. */
export function sendStage(uploadsDone: number, uploads: number, recipients: number, separate: boolean): string {
  if (uploadsDone < uploads) return stepText('Waiting for uploads', uploadsDone, uploads);
  if (separate && recipients > 1) return `Sending to ${recipients} recipients…`;
  return 'Sending…';
}
