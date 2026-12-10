// Progress texts used only by the status pill chunk (progress-task.ts), kept apart from
// progress-core.ts so they do not land in app.js. Tested in progress-core.test.ts.

/** A task that runs longer than this says "Still working…". */
export const STILL_AFTER = 10_000;

/** Second line of a long task: empty until STILL_AFTER. */
export const stillText = (elapsed: number): string => (elapsed >= STILL_AFTER ? 'Still working…' : '');

/** Error text for a failed request: an HTTP status, 'network', an Error or a string. */
export function errorText(err: unknown): string {
  if (err === 'network' || err === 0) return 'No connection. Check the network and try again.';
  if (typeof err === 'number') {
    if (err === 400) return 'The server refused it (check the input).';
    if (err === 401 || err === 403) return 'Signed out. Log in again.';
    if (err === 413) return 'Too large.';
    if (err >= 502 && err <= 504) return 'The server is restarting. Try again in a moment.';
    return `Server error (${err}).`;
  }
  if (err instanceof Error && err.message) return err.message;
  if (typeof err === 'string' && err) return err;
  return 'Something went wrong.';
}
