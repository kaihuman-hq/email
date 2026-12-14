// Project picker: projects of the server (WP-M4 `projects.list`) plus the names on the threads;
// "New project" creates on add (the `project` op creates it). `single` = compose: pick one.
import { useProjects } from '../data/queries-triage';
import { Picker } from './Picker';

export function ProjectPicker({ open, onClose, lists, onDone, single }: {
  open: boolean; onClose: () => void; lists: string[][]; onDone: (d: { add: string[]; remove: string[] }) => void; single?: boolean;
}) {
  const q = useProjects();
  return (
    <Picker open={open} onClose={onClose} title="Project" lists={lists} onDone={onDone} single={single}
      items={(q.data ?? []).map((p) => ({ name: p.name, hue: p.hue }))}
      placeholder="Find or start a project" createWord="New project" />
  );
}
