// /api/v1 additions for inbox zero (docs/plans/zero-plan.md section 5; server: server/src/zero/**,
// server/src/web/api/**). WP-M owns this file; types.ts merges `ApiZero` into `Api`.
import type { Container, Id, RuleAction } from './types';

export type SweepAction = 'done' | 'delete' | 'delete_after' | 'move' | 'unsub_delete' | 'snooze' | 'keep';
export type SweepSource = 'expired' | 'superseded' | 'proposed' | 'notice' | 'feed' | 'todo' | 'rest';

/** A suggested action or an alternative (`days` for delete_after, `to` for move, `until` for snooze). */
export interface SweepChoice { action: SweepAction; days?: number; to?: Container; until?: number }
export interface SweepSample { id: Id; subject: string; at: number }
export interface SweepRule { key: string; text: string; action: RuleAction }
export interface SweepBatch {
  id: string; source: SweepSource; title: string; count: number; unread: number; why: string;
  ids: Id[]; sample: SweepSample[];
  /** Absent for mixed batches (proposals, old to-dos, the rest). */
  avatar?: { addr: string; name: string };
  suggest: SweepChoice; alts: SweepChoice[]; rule?: SweepRule;
}
/** `setup.*` true = offer that part of the one-time setup card. */
export interface Sweep {
  batches: SweepBatch[];
  setup: { notice_rules: boolean; feed_expire: boolean };
  total: number; est_seconds: number;
}

/** `POST /actions` op; `sweep_undo` and other undo shapes come from the server and go back unchanged. */
export type OpZero =
  | { op: 'sweep'; batch: string; ids: Id[]; action: SweepAction; days?: number; to?: Container; until?: number; rule?: boolean }
  /** Undo of a sweep op: the server's answer goes back unchanged (`undo` server-side; `batch` / `ids` in the fixture). */
  | { op: 'sweep_undo'; undo: unknown }
  | { op: 'sweep_undo'; batch: string; ids: Id[] };

/** One action a suggestion offers (`days` for delete_after, `to` for move). */
export interface SuggestAction { id: 'delete' | 'delete_after' | 'archive' | 'move'; days?: number; to?: Container }
/** Attached to an action result when that action crossed a bar ("Always delete from Stripe?"). */
export interface SuggestNow { key: string; text: string; actions: SuggestAction[] }
export interface RuleSuggestion extends SuggestNow { evidence: { n: number; unopened: number; days: number } }
/** Merged into OpResult. */
export interface OpResultZero { suggest?: SuggestNow; done?: Id[]; rule_id?: string | number }

export interface AcceptIn { key: string; action: SuggestAction['id']; days?: number; to?: Container; apply: boolean }
export interface SetupIn { notice_rules: string[]; feed_expire_days?: number; records_expire_days?: number }

/** Inbox-zero methods of the Api (WP-M). */
export interface ApiZero {
  sweep(tzo: number): Promise<Sweep>;
  sweepSetup(input: SetupIn): Promise<{ rules: string[] }>;
  suggestions(): Promise<{ items: RuleSuggestion[] }>;
  suggestionAccept(input: AcceptIn): Promise<{ rule_id: string; applied: number }>;
  suggestionDismiss(key: string): Promise<{ until: number }>;
}
