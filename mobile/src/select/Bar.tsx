// Selection bar: count, Cancel / count / Select all, then Delete (filled), Done, Move, Label, More. Sits just above the floating
// dock (which stays: it is app-wide) on a paper card, in the thumb zone.
import { Pressable, StyleSheet, Text, View } from 'react-native';
import type { View2 } from '../api/types-triage';
import { barActs, type BarKey } from './select-core.ts';
import { useDockInset } from '../ui/Dock';
import { usePalette } from '../actions/palette';
import { lift } from '../theme';
import { font, space } from '../theme/tokens';

export type BarAct = BarKey;
const LABEL: Record<BarKey, string> = { delete: 'Delete', done: 'Done', move: 'Move', label: 'Label', more: 'More' };

export function Bar({ n, total, view, onAct, onCancel, onToggleAll, stacks = false }: {
  /** A stack is picked: only Delete and Done apply to whole stacks. */
  stacks?: boolean;
  n: number; total: number; view: View2; onAct: (a: BarAct) => void; onCancel: () => void; onToggleAll: () => void;
}) {
  const p = usePalette();
  const dock = useDockInset();
  const none = n === 0;
  const allOn = total > 0 && n >= total;
  return (
    <View accessibilityViewIsModal={false} style={[st.bar, { bottom: dock - 20, backgroundColor: p.card, borderColor: p.line2 }, lift(p, 2)]}>
      <View style={st.top}>
        <Pressable accessibilityRole="button" accessibilityLabel="Cancel selection" onPress={onCancel} style={st.hit}>
          <Text style={[st.btn, { color: p.fg2 }]}>Cancel</Text>
        </Pressable>
        <Text style={[st.count, { color: p.fg }]} accessibilityLiveRegion="polite">{n} selected</Text>
        <Pressable accessibilityRole="button" accessibilityLabel={allOn ? 'Select none' : 'Select all'} onPress={onToggleAll} style={st.hit}>
          <Text style={[st.btn, { color: p.accText }]}>{allOn ? 'Select none' : 'Select all'}</Text>
        </Pressable>
      </View>
      <View style={st.actions}>
        {barActs(view).map((id) => id === 'delete' ? (
          <Pressable key={id} accessibilityRole="button" accessibilityLabel="Delete" accessibilityState={{ disabled: none }} disabled={none}
            onPress={() => onAct(id)} style={[st.pill, { backgroundColor: p.bad, opacity: none ? 0.4 : 1 }]}>
            <Text style={[st.btn, { color: p.onAcc }]}>Delete</Text>
          </Pressable>
        ) : (() => { const off = none || (stacks && id !== 'done'); return (
          <Pressable key={id} accessibilityRole="button" accessibilityLabel={LABEL[id]} accessibilityState={{ disabled: off }} disabled={off}
            onPress={() => onAct(id)} style={[st.hit, { opacity: off ? 0.4 : 1 }]}>
            <Text style={[st.btn, { color: p.accText }]}>{view === 'trash' && id === 'done' ? 'Restore' : view === 'spam' && id === 'done' ? 'Not spam' : LABEL[id]}</Text>
          </Pressable>
        ); })())}
      </View>
    </View>
  );
}

const st = StyleSheet.create({
  bar: { position: 'absolute', left: space.m, right: space.m, borderRadius: 18, borderWidth: StyleSheet.hairlineWidth, paddingHorizontal: space.m, paddingVertical: space.xs },
  top: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  count: { fontFamily: font.sansSemi, fontSize: 15, paddingLeft: space.xs },
  actions: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  pill: { minHeight: 40, minWidth: 44, borderRadius: 999, paddingHorizontal: space.l, justifyContent: 'center', alignItems: 'center' },
  hit: { minHeight: 44, minWidth: 44, justifyContent: 'center', alignItems: 'center', paddingHorizontal: space.xs },
  btn: { fontFamily: font.sansMedium, fontSize: 16 },
});
