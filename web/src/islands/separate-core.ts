// "Send separately" (mail merge style): pure rules, tested in separate-core.test.ts.
// POST /send `separate=1`: new mail only, 2+ To, Cc and Bcc empty (the server answers 400 otherwise).

/** Addresses of a recipient list (comma / semicolon separated), blanks dropped. */
export const addresses = (list: string): string[] => list.split(/[,;]/).map((s) => s.trim()).filter(Boolean);

/** The toggle is offered for 2+ To addresses. */
export const offer = (to: string): boolean => addresses(to).length >= 2;

/** On and still valid: 2+ To and nothing in Cc / Bcc. */
export const active = (on: boolean, to: string, cc: string, bcc: string): boolean =>
  on && offer(to) && !addresses(cc).length && !addresses(bcc).length;

/** Bare address of `Name <a@b>` / `a@b`. */
const bare = (e: string): string => /<([^>]*)>\s*$/.exec(e)?.[1]?.trim() ?? e;

/** "3 separate emails to a@x, b@x, c@x" (first three, then "+n more"). Mirrors `summary_separate` on the server. */
export function summarySeparate(to: string): string {
  const a = addresses(to).map(bare);
  const shown = a.slice(0, 3).join(', ');
  return `${a.length} separate emails to ${shown}${a.length > 3 ? ` +${a.length - 3} more` : ''}`;
}

/** Footer line of the composer while the toggle is on. */
export const summaryLine = (to: string): string => `Plain text + HTML · ${summarySeparate(to)} · new conversations`;

/** Send-check confirm (send-core): one question for N emails. */
export const confirmText = (n: number): string => `This sends ${n} separate emails, one per recipient.`;

/** Send toast text while the countdown runs. */
export const toastText = (n: number, left: number): string => `Sending ${n} emails… ${left}s `;

// The send toast is rendered by the server; the composer notes how many emails the request carries.
let sending = 0;
export const noteSending = (n: number): void => { sending = n; };
/** Emails of the send just made (0 = one normal mail); read once by the toast. */
export const takeSending = (): number => { const n = sending; sending = 0; return n; };
