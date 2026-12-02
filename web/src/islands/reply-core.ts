// Pure helpers of the reply view (islands/reply.ts). `summary` mirrors
// `reply_templates::summary` on the server.
export type Mode = 'reply' | 'all' | 'forward';
export type Quote = 'below' | 'selection' | 'none';

export const QUOTE_KEY = 'reply-quote';

/** "Plain text + HTML · quotes Maya's message · threaded in Gmail". */
export function summary(mode: Mode, quote: Quote, whose: string, attachments: boolean): string {
  const what =
    mode === 'forward'
      ? `forwards ${whose} message${attachments ? ' · attachments not included' : ''}`
      : quote === 'below' ? `quotes ${whose} message` : quote === 'selection' ? 'quotes your selection' : 'no quote';
  return `Plain text + HTML · ${what} · threaded in Gmail`;
}

const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MO = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const p2 = (n: number): string => String(n).padStart(2, '0');

/** `On Tue, 1 Dec 2026 at 10:00, Maya Lin <maya@x.com> wrote:` (local time, like the server's with `tz`). */
export function attribution(d: Date, name: string, addr: string): string {
  const who = name && name !== addr ? `${name} <${addr}>` : addr;
  const when = `${WD[d.getDay()]}, ${d.getDate()} ${MO[d.getMonth()]} ${d.getFullYear()} at ${p2(d.getHours())}:${p2(d.getMinutes())}`;
  return `On ${when}, ${who} wrote:`;
}

/** Remembered quote choice (`selection` is never remembered: it depends on the moment). */
export function savedQuote(): Quote {
  try {
    return localStorage.getItem(QUOTE_KEY) === 'none' ? 'none' : 'below';
  } catch {
    return 'below';
  }
}

export function saveQuote(q: Quote): void {
  if (q === 'selection') return;
  try { localStorage.setItem(QUOTE_KEY, q); } catch { /* private mode */ }
}
