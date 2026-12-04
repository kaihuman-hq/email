// Move picker targets, in sidebar order (digits 1–6 pick them, like the container keys).
// Helper copy mirrors server/src/web/help.rs.

export interface MoveTarget { value: string; name: string; desc: string }

export const MOVE_TARGETS: MoveTarget[] = [
  { value: 'screener', name: 'Screener', desc: 'First-time senders wait here until you decide.' },
  { value: 'needs-answer', name: 'Needs answer', desc: 'Conversations waiting for your reply.' },
  { value: 'waiting', name: 'Waiting', desc: 'Parked until the other side replies.' },
  { value: 'feed', name: 'Feed', desc: 'Newsletters and updates to read at leisure.' },
  { value: 'paper-trail', name: 'Records', desc: 'Receipts, confirmations and notifications you keep but don’t act on.' },
  { value: 'done', name: 'Done', desc: 'Finished conversations, out of your way but searchable.' },
  { value: 'todo', name: 'To do', desc: 'Your follow-ups, out of the lists.' },
];

/** Targets a sender rule can route to ("always from this sender"). */
export const ALWAYS_TARGETS = new Set(['needs-answer', 'feed', 'paper-trail']);
