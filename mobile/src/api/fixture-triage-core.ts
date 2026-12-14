// Fixture back end, triage part (pure; WP-M3 fills it). `triage(ctx)` is spread into the fixture
// Api; `listTriage` pages the v2 views; `applyTriage` runs the v2 ops (`Op2`) against the store and answers null for ops it does
// not know (fixture-core.ts then answers `unknown_op`).
import type { ApiTriage, ListPage, Op, OpResult, View2 } from './types.ts';
import type { FixtureCtx } from './fixture-core.ts';

export function triage(_ctx: FixtureCtx): ApiTriage {
  return {};
}

export function applyTriage(_ctx: FixtureCtx, _op: Op): OpResult | null {
  return null;
}

/** Pages of the v2 views (spam, trash, needs-you, label, project); null = empty page. */
export function listTriage(_ctx: FixtureCtx, _view: View2, _q: { after?: string; l?: string; p?: string }): ListPage | null {
  return null;
}
