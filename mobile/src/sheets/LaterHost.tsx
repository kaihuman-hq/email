// Mount once (layout). Shows the Later sheet for askLater() and answers with the ops of the choice.
import { useEffect } from 'react';
import { Later } from './Later';
import { answer, hostMounted, useCurrentAsk } from './later-store';
import { formatFuture } from '../when-core.ts';

export function LaterHost() {
  // Unmounting with a sheet open answers it (closed), so the asking row does not wait forever.
  useEffect(() => { const off = hostMounted(); return () => { off(); answer(null); }; }, []);
  const ask = useCurrentAsk();
  const ids = ask?.ids ?? [];
  return (
    <Later
      open={!!ask}
      onClose={() => answer(null)}
      onPick={(until) => answer({ ops: [{ op: 'snooze', ids, until }], label: `Until ${formatFuture(new Date(until * 1000), new Date())}` })}
      onTodo={() => answer({ ops: [{ op: 'todo', ids, on: true }], label: 'To do' })}
      onAside={() => answer({ ops: [{ op: 'aside', ids, on: true }], label: 'Set aside' })}
    />
  );
}
