// Agent drafts (plan WP-C owner UI): Send stays off until every first-contact recipient is ticked.
// The server enforces the same rule (`web/agent_draft_routes.rs::check_send`); this only spares a
// round trip. Pure, tested in agent-draft-core.test.ts.

export interface Tick { addr: string; checked: boolean }

/** Addresses the owner ticked, as sent in the form field `ack` (comma separated). */
export const ackValue = (ticks: Tick[]): string => ticks.filter((t) => t.checked).map((t) => t.addr).join(',');

/** Send is allowed when nothing is unticked. */
export const canSend = (ticks: Tick[]): boolean => ticks.every((t) => t.checked);

/** Hint under the disabled Send button. */
export const waitText = (ticks: Tick[]): string => {
  const n = ticks.filter((t) => !t.checked).length;
  return n === 0 ? '' : n === 1 ? 'Tick the first-contact recipient to send' : `Tick ${n} first-contact recipients to send`;
};
