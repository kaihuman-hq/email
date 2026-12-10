// Send checks (v20 WP-E): pure rules run before a message goes to the outbox.
// Block = an address that cannot work; confirm = probably a slip, the user may send anyway.
import { addresses } from './islands/separate-core.ts';

export interface SendInput { to: string; cc: string; bcc: string; subject: string; body: string; hasFile: boolean; separate?: boolean }
export interface Result {
  block: { field: 'to' | 'cc' | 'bcc'; bad: string[] }[];
  confirm: ('attachment' | 'subject')[];
  /** Number of separate emails when "Send separately" is on, else 0. */
  emails: number;
}

/** Text the sender wrote: everything before the signature (`-- `), a quote (`>`, "On … wrote:") or a forward block. */
export function bodyText(body: string): string {
  const lines = body.split('\n');
  const end = lines.findIndex((l) => /^-- ?$/.test(l) || /^>/.test(l) || /^(On|Am) .+(wrote|schrieb).*:\s*$/.test(l) || /^-{5,} ?(Forwarded|Weitergeleitete)/i.test(l));
  return (end < 0 ? lines : lines.slice(0, end)).join('\n').replace(/\n+$/, '\n').replace(/^\n+$/, '');
}

const WORDS = /(^|[^\p{L}])(attach\p{L}*|anbei|anhang|angeh(?:ä|ae)ngt)(?![\p{L}])/iu;
export const mentionsAttachment = (text: string): boolean => WORDS.test(text);

/** Entries of a recipient list that cannot be an address (no `@`, or a space inside it). */
export function badAddresses(list: string): string[] {
  return list.split(/[,;]/).map((s) => s.trim()).filter(Boolean).filter((e) => {
    const m = /<([^>]*)>\s*$/.exec(e);
    const a = (m ? m[1]! : e).trim();
    return !a.includes('@') || /\s/.test(a) || a.startsWith('@') || a.endsWith('@');
  });
}

export function check(i: SendInput): Result {
  const block: Result['block'] = [];
  for (const field of ['to', 'cc', 'bcc'] as const) {
    const bad = badAddresses(i[field]);
    if (bad.length) block.push({ field, bad });
  }
  const confirm: Result['confirm'] = [];
  if (!i.subject.trim()) confirm.push('subject');
  if (!i.hasFile && mentionsAttachment(bodyText(i.body))) confirm.push('attachment');
  const emails = i.separate ? addresses(i.to).length : 0;
  return { block, confirm, emails: emails >= 2 ? emails : 0 };
}

export const CONFIRM_TEXT: Record<Result['confirm'][number], string> = {
  attachment: 'You mention an attachment, but no file is attached.',
  subject: 'This message has no subject.',
};
