// Multi-select for every list: state, picks (stacks pick all their threads), the bar and its sheets.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AccessibilityInfo } from 'react-native';
import type { Container, Item, Stack } from '../api/types';
import type { View2 } from '../api/types-triage';
import { haptics } from '../actions/haptics';
import { act } from '../ui/acts';
import { doneOps, trashOps } from '../ui/acts-core.ts';
import { pickOps } from '../sheets/picker-core.ts';
import { BottomSheet, SheetRow } from '../sheets/BottomSheet';
import { LabelPicker } from '../sheets/LabelPicker';
import { Move } from '../sheets/Move';
import { Bar, type BarAct } from './Bar';
import { announce, bulkOps, labelLists, selAll, selEnd, selEnter, selNone, selOff, selToggle, type SelState } from './select-core.ts';
import { useExit } from './useExit';

export function useSelection({ view, items }: { view: View2; items: Item[] }) {
  const [st, setSt] = useState<SelState>(selOff);
  const [sheet, setSheet] = useState<null | 'move' | 'label' | 'more'>(null);
  const sheetRef = useRef(sheet);
  sheetRef.current = sheet;
  const ref = useRef(st);
  const set = useCallback((n: SelState) => {
    const was = ref.current;
    ref.current = n;
    setSt(n);
    if (n.ids.length !== was.ids.length || n.on !== was.on) AccessibilityInfo.announceForAccessibility(announce(n.on ? n.ids.length : 0));
  }, []);
  // A stack is picked as `s:<key>` (the API has no thread ids for it): Done / Delete use stack ops,
  // Move / Label / More apply to the picked threads only.
  const sel = st.ids;
  const picked = useMemo(() => sel.filter((i) => !i.startsWith('s:')), [sel]);
  const ids = useMemo(() => items.flatMap((i) => [i.t === 'stack' ? `s:${i.key}` : i.id]), [items]);

  const pick = useCallback((id: string) => {
    if (!ref.current.on) haptics.armed();
    set(selToggle(ref.current, id));
  }, [set]);
  const pickStack = useCallback((s: Stack) => {
    if (!ref.current.on) haptics.armed();
    set(selToggle(ref.current, `s:${s.key}`));
  }, [set]);
  const enter = useCallback(() => { haptics.armed(); set(selEnter(ref.current)); }, [set]);
  const end = useCallback(() => { setSheet(null); set(selEnd()); }, [set]);
  const all = useCallback(() => set(selAll(ids)), [set, ids]);
  const none = useCallback(() => set(selNone(ref.current)), [set]);
  // Esc with a sheet open closes the sheet only.
  const exit = useCallback(() => { if (sheetRef.current) setSheet(null); else end(); }, [end]);
  useExit(st.on, exit);
  // Rows that left the list (refetch, a new search, another action) drop out of the selection.
  useEffect(() => {
    const cur = ref.current;
    if (!cur.ids.length) return;
    const keep = cur.ids.filter((i) => ids.includes(i));
    if (keep.length !== cur.ids.length) set({ ...cur, ids: keep });
  }, [ids, set]);

  const threads = useMemo(() => items.filter((i) => i.t === 'thread') as { id: string; labels: string[] }[], [items]);
  const lists = useMemo(() => labelLists(threads, picked), [threads, picked]);
  const [spamArmed, setSpamArmed] = useState(false);
  useEffect(() => {
    if (!spamArmed) return;
    const t = setTimeout(() => setSpamArmed(false), 4000);
    return () => clearTimeout(t);
  }, [spamArmed]);
  useEffect(() => { if (sheet !== 'more') setSpamArmed(false); }, [sheet]);

  const bulk = useCallback((a: Parameters<typeof bulkOps>[0]) => { const b = bulkOps(a, picked, view);
    const stacks = items.filter((i) => i.t === 'stack' && sel.includes(`s:${i.key}`));
    const extra = a === 'done' ? stacks.flatMap((i) => doneOps(i, view as never)) : a === 'trash' ? stacks.flatMap(trashOps) : [];
    const ops = [...(picked.length ? b.ops : []), ...extra];
    if (ops.length) act(ops, ops === b.ops || !extra.length ? b.label : `${picked.length + stacks.length} ${a === 'trash' ? 'deleted' : 'done'}`);
    end(); }, [sel, picked, items, view, end]);
  const onBar = (a: BarAct) => {
    if (a === 'done') bulk('done');
    else if (a === 'delete') bulk('trash');
    else setSheet(a);
  };
  const plain = (ops: Parameters<typeof act>[0], label: string) => {
    if (!ops.length) { setSheet(null); return; }
    act(ops, label); end();
  };
  const spam = () => {
    if (!spamArmed) { haptics.warning(); setSpamArmed(true); return; }
    setSpamArmed(false);
    plain([{ op: 'spam', ids: picked }], 'Marked as spam');
  };

  const layer = (
    <>
      {st.on ? <Bar stacks={picked.length !== sel.length} n={sel.length} total={ids.length} view={view} onAct={onBar} onCancel={end} onToggleAll={sel.length >= ids.length ? none : all} /> : null}
      <Move open={sheet === 'move'} onClose={() => setSheet(null)}
        onMove={(to: Container) => bulk({ move: to })} onDelete={() => bulk('trash')} />
      <LabelPicker open={sheet === 'label'} onClose={() => setSheet(null)} lists={lists}
        onDone={(d) => plain(pickOps('label', picked, d), 'Labels updated')} />
      <BottomSheet open={sheet === 'more'} onClose={() => setSheet(null)} title="More">
        <SheetRow label="Mark read" onPress={() => plain([{ op: 'read', ids: picked }], 'Marked read')} />
        <SheetRow label="Mark unread" onPress={() => plain([{ op: 'unread', ids: picked }], 'Marked unread')} />
        {view === 'spam' || view === 'trash' ? null : <SheetRow label="Spam" danger sub={spamArmed ? 'Tap again to mark as spam' : undefined} onPress={spam} />}
        {view === 'spam' || view === 'trash' ? null : <SheetRow label="Mute" onPress={() => plain([{ op: 'mute', ids: picked, on: true }], 'Muted')} />}
      </BottomSheet>
    </>
  );
  return { selecting: st.on, sel, isSel: (id: string) => sel.includes(id), stackSel: (s: Stack) => sel.includes(`s:${s.key}`), pick, pickStack, enter, all, end, layer };
}
