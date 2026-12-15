// Delete in…: one row per configured day count ("In 30 days", "Deletes Fri 9 Jan"; read in full),
// "Cancel deletion" when the thread has a date (`days` 0).
import { deletePresets, formatDay } from '../when-core.ts';
import { ActionRow } from './ActionRow';
import { BottomSheet } from './BottomSheet';

export function DeleteIn({ open, onClose, days, current, onPick }: {
  open: boolean; onClose: () => void; days?: number[]; current?: string; onPick: (days: number) => void;
}) {
  const now = new Date();
  return (
    <BottomSheet open={open} onClose={onClose} title="Delete in…">
      {deletePresets(now, days?.length ? days : undefined).map((p) => (
        <ActionRow key={p.days} label={p.label} sub={`Deletes ${formatDay(p.date, now)}`}
          a11y={`${p.label}, deletes ${formatDay(p.date, now, true)}`} onPress={() => onPick(p.days)} />
      ))}
      {current ? (
        <ActionRow label="Cancel deletion" sub={`Now deletes ${formatDay(current, now)}`}
          a11y={`Cancel deletion, now deletes ${formatDay(current, now, true)}`} onPress={() => onPick(0)} />
      ) : null}
    </BottomSheet>
  );
}
