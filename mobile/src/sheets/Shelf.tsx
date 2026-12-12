// Shelf sheet (R2 3.4): the list title opens it. Containers, then To do / Set aside / Snoozed,
// each with its count (unread in ink, else the total muted). Remembering the choice is the caller's.
import { StyleSheet, View } from 'react-native';
import type { Counts, View as MailView } from '../api/types';
import { usePalette } from '../actions/palette';
import { BottomSheet, SheetRow } from './BottomSheet';

export const VIEW_LABEL: Record<MailView, string> = {
  screener: 'Screener', 'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed',
  'paper-trail': 'Records', done: 'Done', todos: 'To do', 'set-aside': 'Set aside', snoozed: 'Snoozed',
};

const MAIN: MailView[] = ['needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];
const PARKED: MailView[] = ['todos', 'set-aside', 'snoozed'];

export interface ShelfProps {
  open: boolean;
  onClose: () => void;
  onPick: (view: MailView) => void;
  counts: Counts;
  current?: MailView;
}

function countText(counts: Counts, v: MailView): { text?: string; strong: boolean } {
  const c = counts[v];
  if (!c) return { strong: false };
  if (c.unread > 0) return { text: String(c.unread), strong: true };
  return { text: c.total > 0 ? String(c.total) : undefined, strong: false };
}

export function Shelf({ open, onClose, onPick, counts, current }: ShelfProps) {
  const pal = usePalette();
  const row = (v: MailView) => {
    const c = countText(counts, v);
    return <SheetRow key={v} label={VIEW_LABEL[v]} right={c.text} strong={c.strong} current={v === current} onPress={() => onPick(v)} />;
  };
  return (
    <BottomSheet open={open} onClose={onClose} label="Choose a view">
      {MAIN.map(row)}
      <View style={[s.gap, { borderBottomColor: pal.line2 }]} />
      {PARKED.map(row)}
    </BottomSheet>
  );
}

const s = StyleSheet.create({ gap: { height: 10, borderBottomWidth: StyleSheet.hairlineWidth } });
