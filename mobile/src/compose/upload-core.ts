// Uploads in flight while composing: Send waits for them ("Waiting for uploads (2 of 3)…") and
// then goes by itself; an upload that fails while Send waits stops the send (like the web).

export interface UploadState { total: number; done: number; failed: number }
export interface Settled { ok: boolean; failed: number }

export function uploads() {
  let total = 0;
  let done = 0;
  let failed = 0;
  /** Failures since the oldest open `settled()` call. */
  let waiters: { failedAt: number; resolve: (r: Settled) => void }[] = [];
  const busy = () => done < total;
  const flush = () => {
    if (busy()) return;
    const ws = waiters;
    waiters = [];
    for (const w of ws) { const f = failed - w.failedAt; w.resolve({ ok: f === 0, failed: f }); }
  };
  return {
    /** `n` files start uploading (a finished batch starts the count afresh). */
    start(n: number) { if (!busy()) { total = 0; done = 0; } total += n; },
    /** One upload ended. */
    one(ok: boolean) { done += 1; if (!ok) failed += 1; flush(); },
    busy,
    state: (): UploadState => ({ total, done, failed }),
    /** Resolves once nothing is in flight; `ok` false when an upload failed meanwhile. */
    settled(): Promise<Settled> {
      if (!busy()) return Promise.resolve({ ok: true, failed: 0 });
      return new Promise((resolve) => waiters.push({ failedAt: failed, resolve }));
    },
  };
}

/** Send button text while waiting. */
export const waitText = (s: UploadState): string => `Waiting for uploads (${Math.min(s.done, s.total)} of ${s.total})…`;
