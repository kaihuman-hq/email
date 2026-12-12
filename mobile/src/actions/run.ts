// Stub; WP-M2 replaces it (undo pill, haptics). Screens call runOps for every action.
import type { ActionsOut, Op } from '../api/types';
import { currentApi } from '../data/session';

export async function runOps(ops: Op[], _label: string): Promise<ActionsOut> {
  return currentApi().actions(ops);
}
