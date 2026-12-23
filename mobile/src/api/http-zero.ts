// HTTP back end, inbox-zero methods (spread into httpApi in http.ts). Thread ids are strings in
// the app: numeric ids in the answers are turned into strings here.
import type { ApiZero, Sweep } from './types';
import type { HttpCtx } from './http';

const s = (v: unknown) => String(v);

export function normSweep(x: Sweep): Sweep {
  return {
    ...x,
    batches: x.batches.map((b) => ({ ...b, ids: b.ids.map(s), sample: b.sample.map((m) => ({ ...m, id: s(m.id) })) })),
  };
}

export function zeroHttp(ctx: HttpCtx): ApiZero {
  const { call, qs } = ctx;
  return {
    sweep: async (tzo) => normSweep(await call<Sweep>('GET', '/sweep' + qs({ tzo }))),
    sweepSetup: (input) => call('POST', '/sweep/setup', input),
    suggestions: () => call('GET', '/suggestions'),
    suggestionAccept: async (input) => {
      const r = await call<{ rule_id: string | number; applied: number }>('POST', '/suggestions/accept', input);
      return { rule_id: s(r.rule_id), applied: r.applied ?? 0 };
    },
    suggestionDismiss: (key) => call('POST', '/suggestions/dismiss', { key }),
  };
}
