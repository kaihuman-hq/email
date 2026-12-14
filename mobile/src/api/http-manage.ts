// HTTP back end, manage methods (WP-M4 fills it; spread into httpApi in http.ts).
import type { ApiManage } from './types';
import type { HttpCtx } from './http';

export function manage(_ctx: HttpCtx): ApiManage {
  return {};
}
