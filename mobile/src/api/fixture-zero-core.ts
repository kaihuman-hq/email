// Fixture back end, inbox-zero part (pure, in-memory): a demo Sweep, the `sweep` op with exact
// undo, rule suggestions, and a suggestion on the first Done / Delete of a machine sender.
// The Sweep's threads are its own (not in the fixture lists); acting moves the view counts.
import type { Container, Op, OpResult, Thread } from './types.ts';
import type {
  AcceptIn, ApiZero, OpZero, RuleSuggestion, SetupIn, SuggestNow, Sweep, SweepBatch,
} from './types-zero.ts';
import type { FixtureCtx } from './fixture-core.ts';

const DAY = 86400;
const clone = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

/** Where a demo batch's threads live (count moves). */
type From = Container | 'todos';
interface Seeded { batch: SweepBatch; from: From }

export function demoSweep(now: number): Seeded[] {
  const s = (id: string, subject: string, ago: number) => ({ id, subject, at: now - ago });
  return [
    { from: 'needs-answer', batch: {
      id: 'expired:code', source: 'expired', title: 'Login codes', count: 2, unread: 2, why: '2 codes older than a day',
      ids: ['9901', '9902'], sample: [s('9901', 'Your Bitpanda login code', 2 * DAY), s('9902', 'Verification code 448 201', 3 * DAY)],
      avatar: { addr: 'no-reply@bitpanda.example', name: 'Login codes' },
      suggest: { action: 'delete' }, alts: [{ action: 'done' }, { action: 'keep' }],
    } },
    { from: 'needs-answer', batch: {
      id: 'superseded:gh:acme/web', source: 'superseded', title: 'GitHub · acme/web', count: 3, unread: 3,
      why: 'CI passed after these failed', ids: ['9903', '9904', '9905'],
      sample: [s('9903', 'Run failed: deploy (main)', 5 * 3600), s('9904', 'Run failed: test (main)', 8 * 3600), s('9905', 'Run failed: lint (main)', DAY)],
      avatar: { addr: 'notifications@github.com', name: 'GitHub' },
      suggest: { action: 'done' }, alts: [{ action: 'delete' }, { action: 'keep' }],
    } },
    { from: 'needs-answer', batch: {
      id: 'notice:from:noreply@stripe.example', source: 'notice', title: 'Stripe', count: 5, unread: 4,
      why: '4 of 5 unopened · last 14 days', ids: ['9910', '9911', '9912', '9913', '9914'],
      sample: [s('9910', 'Your receipt from Acme Hosting #2231', 2 * DAY), s('9911', 'Payout of €1,240.00 is on its way', 4 * DAY), s('9912', 'Your receipt from Fonts Co #88', 9 * DAY)],
      avatar: { addr: 'noreply@stripe.example', name: 'Stripe' },
      suggest: { action: 'move', to: 'feed' },
      alts: [{ action: 'done' }, { action: 'delete' }, { action: 'delete_after', days: 7 }, { action: 'keep' }],
      rule: { key: 'from:noreply@stripe.example', text: 'Always send Stripe to Feed', action: { type: 'move', container: 'feed' } },
    } },
    { from: 'needs-answer', batch: {
      id: 'notice:from:info@mediamarkt.example', source: 'notice', title: 'MediaMarkt', count: 3, unread: 1,
      why: 'Order updates · never answered', ids: ['9915', '9916', '9917'],
      sample: [s('9915', 'Your order has been delivered', DAY), s('9916', 'Your order is on its way', 3 * DAY), s('9917', 'Order confirmed: 1043-881', 5 * DAY)],
      avatar: { addr: 'info@mediamarkt.example', name: 'MediaMarkt' },
      suggest: { action: 'move', to: 'paper-trail' },
      alts: [{ action: 'done' }, { action: 'delete_after', days: 30 }, { action: 'keep' }],
      rule: { key: 'from:info@mediamarkt.example', text: 'Always send MediaMarkt to Records', action: { type: 'move', container: 'paper-trail' } },
    } },
    { from: 'feed', batch: {
      id: 'feed:from:digest@dev.example', source: 'feed', title: 'DEV digest', count: 6, unread: 6,
      why: '0 of 6 opened in 30 days', ids: ['9920', '9921', '9922', '9923', '9924', '9925'],
      sample: [s('9920', 'Top posts this week: Rust in production', DAY), s('9921', 'Top posts this week: CSS :has()', 8 * DAY)],
      avatar: { addr: 'digest@dev.example', name: 'DEV digest' },
      suggest: { action: 'unsub_delete' }, alts: [{ action: 'done' }, { action: 'delete' }, { action: 'keep' }],
      rule: { key: 'from:digest@dev.example', text: 'Skip the inbox for DEV digest', action: { type: 'archive' } },
    } },
    { from: 'todos', batch: {
      id: 'todo:stale', source: 'todo', title: 'Old to-dos', count: 2, unread: 0,
      why: 'In To do for more than 14 days', ids: ['9930', '9931'],
      sample: [s('9930', 'Renew the passport', 21 * DAY), s('9931', 'Send the bike in for service', 30 * DAY)],
      avatar: { addr: 'me@kaihuman.example', name: 'To do' },
      suggest: { action: 'keep' }, alts: [{ action: 'done' }, { action: 'snooze' }],
    } },
    { from: 'feed', batch: {
      id: 'rest', source: 'rest', title: 'Feed & Records, older than 3 days', count: 12, unread: 12,
      why: 'Unread, older than 3 days', ids: Array.from({ length: 12 }, (_, i) => String(9940 + i)),
      sample: [s('9940', 'Weekend reading: slow mornings', 4 * DAY), s('9941', 'Field notes no. 112', 6 * DAY)],
      avatar: { addr: 'feed@kaihuman.example', name: 'Feed' },
      suggest: { action: 'done' }, alts: [{ action: 'delete' }, { action: 'keep' }],
    } },
  ];
}

export function demoSuggestions(): RuleSuggestion[] {
  return [
    { key: 'from:noreply@parcelpost.example', text: 'You deleted 5 from Parcel Post, 4 unopened. Always delete?',
      evidence: { n: 5, unopened: 4, days: 14 }, actions: [{ id: 'delete' }, { id: 'delete_after', days: 7 }] },
    { key: 'list:weekly.pagewise.example', text: 'Skip the inbox for Pagewise (straight to Done)?',
      evidence: { n: 6, unopened: 6, days: 30 }, actions: [{ id: 'archive' }] },
  ];
}

const MACHINE = /^(no-?reply|notifications?|news(letter)?|hello|support|status|shop|info|letters|editor|cook|links|diary|digest)@/i;

interface ZeroState {
  sweep: Seeded[];
  setup: { notice_rules: boolean; feed_expire: boolean };
  /** batch id -> what the act did (undo). */
  acted: Map<string, { op: OpZero; from?: From; to?: From; n: number; unread: number; rule?: string }>;
  suggestions: RuleSuggestion[];
  offered: Set<string>;
  rules: number;
}
const states = new WeakMap<FixtureCtx, ZeroState>();
function state(ctx: FixtureCtx): ZeroState {
  let st = states.get(ctx);
  if (!st) {
    st = { sweep: demoSweep(ctx.now()), setup: { notice_rules: true, feed_expire: true }, acted: new Map(),
      suggestions: demoSuggestions(), offered: new Set(), rules: 0 };
    states.set(ctx, st);
  }
  return st;
}

const fail = (code: string): never => { throw Object.assign(new Error(code), { code }); };

export function zero(ctx: FixtureCtx): ApiZero {
  return {
    sweep: async () => {
      const st = state(ctx);
      const batches = st.sweep.filter((x) => !st.acted.has(x.batch.id)).map((x) => clone(x.batch));
      const total = batches.reduce((n, b) => n + b.count, 0);
      return { batches, setup: { ...st.setup }, total, est_seconds: batches.length * 15 } satisfies Sweep;
    },
    sweepSetup: async (input: SetupIn) => {
      const st = state(ctx);
      st.setup = { notice_rules: false, feed_expire: false };
      return { rules: input.notice_rules.map(() => `z-rule-${++st.rules}`) };
    },
    suggestions: async () => ({ items: clone(state(ctx).suggestions) }),
    suggestionAccept: async (input: AcceptIn) => {
      const st = state(ctx);
      st.suggestions = st.suggestions.filter((x) => x.key !== input.key);
      st.offered.add(input.key);
      return { rule_id: `z-rule-${++st.rules}`, applied: input.apply ? 2 : 0 };
    },
    suggestionDismiss: async (key: string) => {
      const st = state(ctx);
      st.suggestions = st.suggestions.filter((x) => x.key !== key);
      st.offered.add(key);
      return { until: ctx.now() + 30 * DAY };
    },
  };
}

function shift(ctx: FixtureCtx, v: From | undefined, sign: 1 | -1, n: number, unread: number) {
  if (!v) return;
  ctx.count(v, sign * n, sign * unread);
}

/** `sweep` / `sweep_undo`; null for other ops. */
export function applyZero(ctx: FixtureCtx, op0: Op): OpResult | null {
  if (op0.op !== 'sweep' && op0.op !== 'sweep_undo') return null;
  const st = state(ctx);
  const op = op0 as OpZero;
  const seeded = st.sweep.find((x) => "batch" in op && x.batch.id === op.batch) ?? fail('unknown batch');
  const b = seeded.batch;
  if (op.op === 'sweep_undo') {
    const a = st.acted.get(b.id) ?? fail('not acted');
    st.acted.delete(b.id);
    shift(ctx, a.from, 1, a.n, a.unread);
    shift(ctx, a.to, -1, a.n, a.unread);
    if (a.to === 'done') ctx.data.home.handled_today = Math.max(0, ctx.data.home.handled_today - a.n);
    return { ok: true, undo: [a.op] };
  }
  if (st.acted.has(b.id)) return fail('already done');
  const ids = op.ids.filter((id) => b.ids.includes(id)); // act on ids ∩ batch only
  if (!ids.length) return fail('no ids of this batch');
  const n = ids.length;
  const unread = Math.min(b.unread, n);
  const keep = op.action === 'keep';
  const from: From | undefined = keep ? undefined : seeded.from;
  const to: From | undefined = op.action === 'move' ? op.to
    : op.action === 'done' || op.action === 'delete_after' ? 'done' : undefined;
  shift(ctx, from, -1, n, unread);
  shift(ctx, to, 1, n, unread);
  if (to === 'done') ctx.data.home.handled_today += n;
  const rule = op.rule && b.rule && !keep ? `z-rule-${++st.rules}` : undefined;
  st.acted.set(b.id, { op: { ...op, ids }, from, to, n, unread, rule });
  return { ok: true, done: ids, ...(rule ? { rule_id: rule } : {}), undo: [{ op: 'sweep_undo', batch: b.id, ids }] };
}

/** First Done / Delete of a machine sender's thread: the result offers a rule (once per sender). */
export function zeroAfter(ctx: FixtureCtx, op: Op, r: OpResult): void {
  if (!r.ok || (op.op !== 'done' && op.op !== 'trash') || !('ids' in op)) return;
  const st = state(ctx);
  const t: Thread | undefined = op.ids.map((id) => ctx.thread(id)).find((x) => x && MACHINE.test(x.from.addr));
  if (!t) return;
  const key = `from:${t.from.addr}`;
  if (st.offered.has(key)) return;
  st.offered.add(key);
  const name = t.from.name || t.from.addr;
  const s: SuggestNow = op.op === 'trash'
    ? { key, text: `Always delete mail from ${name}?`, actions: [{ id: 'delete' }, { id: 'delete_after', days: 7 }] }
    : { key, text: `Skip the inbox for ${name}?`, actions: [{ id: 'archive' }] };
  r.suggest = s;
}
