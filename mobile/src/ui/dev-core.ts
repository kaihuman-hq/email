// Row details the desktop list shows (templates.rs `thread_row`): for developer mail (GitHub,
// npm, crates.io) the source + repo as sender, the ref (#482, v1.2.0, 2.0.1) apart from the
// title, and the status / attention chip; for every row the invite, Double-check, category,
// project, delete-on and label chips. Pure, node-tested; Row.tsx draws the result.

export interface DevLike {
  source: string; repo?: string; kind: string; status: string; ref?: string; title: string;
  needs?: string; status_label?: string;
}
export interface InviteLike { kind: string; when?: string; answer?: string }
export interface RowLike {
  from: { name: string; addr: string; mine: boolean };
  subject: string; labels: string[]; needs: boolean;
  state: { delete_on?: string };
  dev?: DevLike; category?: string; warn?: string; invite?: InviteLike; projects?: string[];
}

export type Tone = 'acc' | 'ok' | 'bad' | 'merged' | 'warn' | 'quiet' | 'label';
export interface Chip { text: string; tone: Tone; icon?: 'today' }

const SOURCE: Record<string, string> = { github: 'GitHub', npm: 'npm', crates: 'crates.io' };

export const CATEGORY: Record<string, string> = {
  finance: 'Finance', shopping: 'Shopping', travel: 'Travel', dev: 'Work & Dev', social: 'Social',
  news: 'Newsletters', health: 'Health', civic: 'Gov & Utilities', personal: 'Personal', other: 'Other',
};

/** Sender line, optional ref and subject of a row. */
export function rowHead(t: RowLike): { sender: string; ref?: string; subject: string } {
  const d = t.dev;
  if (d) {
    const src = SOURCE[d.source] ?? d.source;
    const out: { sender: string; ref?: string; subject: string } = {
      sender: d.repo ? `${src} · ${d.repo}` : src,
      subject: d.title || t.subject || '(no subject)',
    };
    if (d.ref) out.ref = d.ref;
    return out;
  }
  return { sender: t.from.mine ? 'You' : t.from.name || t.from.addr, subject: t.subject || '(no subject)' };
}

const STATUS_TONE: Record<string, Tone> = { failed: 'bad', merged: 'merged', passed: 'ok', closed: 'quiet', open: 'quiet', info: 'quiet' };
const KIND_LABEL: Record<string, string> = { invite: 'Invite', update: 'Updated', cancelled: 'Cancelled', reply: 'Reply' };
const ANSWER: Record<string, string> = { yes: 'Going', maybe: 'Maybe', no: 'Not going' };
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const isSchedule = (l: string) => l.toLowerCase() === 'to be deleted' || /^delete\/\d{4}-\d{2}-\d{2}$/i.test(l);

function inviteChip(i: InviteLike): Chip {
  const parts = [KIND_LABEL[i.kind] ?? 'Invite'];
  if (i.kind !== 'reply' && i.when) parts.push(i.when);
  if (i.answer) parts.push(ANSWER[i.answer] ?? i.answer);
  const tone: Tone = i.kind === 'cancelled' ? 'bad' : i.kind === 'reply' ? 'quiet' : 'acc';
  return { text: parts.join(' · '), tone, icon: 'today' };
}

/** Chips in desktop order: invite, Double-check, attention / status, category, projects, delete-on, labels. */
export function rowChips(t: RowLike): Chip[] {
  const out: Chip[] = [];
  if (t.invite) out.push(inviteChip(t.invite));
  if (t.warn) out.push({ text: 'Double-check', tone: 'warn' });
  if (t.needs) out.push({ text: t.dev?.needs ?? 'Needs you', tone: 'acc' });
  else if (t.dev?.status_label) out.push({ text: t.dev.status_label, tone: STATUS_TONE[t.dev.status] ?? 'quiet' });
  if (t.category && !t.dev && CATEGORY[t.category]) out.push({ text: CATEGORY[t.category]!, tone: 'quiet' });
  for (const p of t.projects ?? []) out.push({ text: p, tone: 'quiet' });
  const del = t.state.delete_on?.match(/^\d{4}-(\d{2})-(\d{2})$/);
  if (del) out.push({ text: `Deletes ${Number(del[2])} ${MON[Number(del[1]) - 1]}`, tone: 'bad' });
  const labels = t.labels.filter((l) => !isSchedule(l));
  for (const l of labels.slice(0, 2)) out.push({ text: l, tone: 'label' });
  if (labels.length > 2) out.push({ text: `+${labels.length - 2}`, tone: 'label' });
  return out;
}
