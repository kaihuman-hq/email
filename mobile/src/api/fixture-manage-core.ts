// Fixture back end, manage part (pure; WP-M4 fills it). `manage(ctx)` is spread into the fixture Api.
import type { ApiManage } from './types.ts';
import type { FixtureCtx } from './fixture-core.ts';

export function manage(_ctx: FixtureCtx): ApiManage {
  return {};
}
