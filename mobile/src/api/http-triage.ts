// HTTP back end, triage methods (WP-M3 fills it; spread into httpApi in http.ts).
import type { ApiTriage } from './types';
import type { HttpCtx } from './http';

export function triage(_ctx: HttpCtx): ApiTriage {
  return {};
}
