// Selection bar: count, Done / Move / Label / Delete / More, and Cancel. Sits just above the floating
// dock (which stays: it is app-wide) on a paper card, in the thumb zone.
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useDockInset } from '../ui/Dock';
import { usePalette } from '../actions/palette';
import { lift } from '../theme';
import { font, space } from '../theme/tokens';

export type BarAct = 'done' | 'move' | 'label' | 'delete' | 'more';
const BTN: { id: BarAct; label: string }[] = [
  { id: 'done', label: 'Done' }, { id: 'move', label: 'Move' }, { id: 'label', label: 'Label' }, { id: 'delete', label: 'Delete' }, { id: 'more', label: 'More' },
];

export function Bar({ n, onAct, onCancel }: { n: number; onAct: (a: BarAct) => void; onCancel: () => void }) {
  const p = usePalette();
  const dock = useDockInset();
  return (
    <View accessibilityViewIsModal={false} style={[st.bar, { bottom: dock - 20, backgroundColor: p.card, borderColor: p.line2 }, lift(p, 2)]}>
      <View style={st.top}>
        <Text style={[st.count, { color: p.fg }]} accessibilityLiveRegion="polite">{n} selected</Text>
        <Pressable accessibilityRole="button" accessibilityLabel="Cancel selection" onPress={onCancel} style={st.hit}>
          <Text style={[st.btn, { color: p.fg2 }]}>Cancel</Text>
        </Pressable>
      </View>
      <View style={st.actions}>
        {BTN.map((b) => (
          <Pressable key={b.id} accessibilityRole="button" accessibilityLabel={b.label} onPress={() => onAct(b.id)} style={st.hit}>
            <Text style={[st.btn, { color: b.id === 'delete' ? p.bad : p.accText }]}>{b.label}</Text>
          </Pressable>
        ))}
      </View>
    </View>
  );
}

const st = StyleSheet.create({
  bar: { position: 'absolute', left: space.m, right: space.m, borderRadius: 18, borderWidth: StyleSheet.hairlineWidth, paddingHorizontal: space.m, paddingVertical: space.xs },
  top: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  count: { fontFamily: font.sansSemi, fontSize: 15, paddingLeft: space.xs },
  actions: { flexDirection: 'row', justifyContent: 'space-between' },
  hit: { minHeight: 44, minWidth: 44, justifyContent: 'center', alignItems: 'center', paddingHorizontal: space.xs },
  btn: { fontFamily: font.sansMedium, fontSize: 16 },
});
