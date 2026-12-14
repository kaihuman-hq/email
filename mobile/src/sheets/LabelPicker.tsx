// Label picker: Config labels (app labels and the dev label hidden), checked ones first; Done = one `label` op diff.
import { useConfig } from '../data/queries-triage';
import { Picker } from './Picker';

export function LabelPicker({ open, onClose, lists, onDone }: {
  open: boolean; onClose: () => void; lists: string[][]; onDone: (d: { add: string[]; remove: string[] }) => void;
}) {
  const cfg = useConfig();
  return (
    <Picker open={open} onClose={onClose} title="Labels" lists={lists} onDone={onDone}
      items={(cfg.data?.labels ?? []).map((l) => ({ name: l.name, hue: l.hue, n: l.n }))}
      placeholder="Find or create a label" createWord="Create" dev={cfg.data?.dev_label} />
  );
}
