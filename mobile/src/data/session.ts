// Module-level handle on the active Api, for code outside React (runOps, background refresh).
import type { Api } from '../api/types';

let active: Api | null = null;

export function setCurrentApi(api: Api | null) { active = api; }

export function currentApi(): Api {
  if (!active) throw new Error('no active session');
  return active;
}
