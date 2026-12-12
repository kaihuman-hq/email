// Move sheet: pick a container (Needs answer, Waiting, Feed, Records, Done) or Delete.
import type { Container } from '../api/types';
import { BottomSheet, SheetRow } from './BottomSheet';
import { VIEW_LABEL } from './Shelf';

const TARGETS: Container[] = ['needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];

export interface MoveProps {
  open: boolean;
  onClose: () => void;
  onMove: (to: Container) => void;
  onDelete: () => void;
  /** Where the thread is now (shown as current, still tappable as a no-op close). */
  current?: Container;
}

export function Move({ open, onClose, onMove, onDelete, current }: MoveProps) {
  return (
    <BottomSheet open={open} onClose={onClose} title="Move to">
      {TARGETS.map((c) => (
        <SheetRow
          key={c}
          label={VIEW_LABEL[c]}
          current={c === current}
          onPress={() => (c === current ? onClose() : onMove(c))}
        />
      ))}
      <SheetRow label="Delete" danger onPress={onDelete} />
    </BottomSheet>
  );
}
