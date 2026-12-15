import type { View } from '../api/types';

export const VIEW_TITLE: Record<View, string> = {
  screener: 'Screener', 'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed',
  'paper-trail': 'Records', done: 'Done', todos: 'To do', 'set-aside': 'Set aside', snoozed: 'Snoozed',
};

/** The shelf: containers first, then the pinned views. */
export const SHELF: View[][] = [
  ['needs-answer', 'waiting', 'feed', 'paper-trail', 'done'],
  ['todos', 'set-aside', 'snoozed'],
];

export const VIEW_EMPTY: Record<View, string> = {
  screener: 'No new senders wait at the door.',
  'needs-answer': 'Nobody waits for an answer.',
  waiting: 'You are not waiting on anyone.',
  feed: 'Nothing new to read.',
  'paper-trail': 'No receipts or records here.',
  done: 'Nothing done yet.',
  todos: 'No to-dos. A free mind.',
  'set-aside': 'Nothing set aside.',
  snoozed: 'Nothing sleeping.',
};

export function isView(v: unknown): v is View {
  return typeof v === 'string' && v in VIEW_TITLE;
}
