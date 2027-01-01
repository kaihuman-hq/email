// Buttons under a deck card (R2 3.7): Block · Feed · Records · Let in. Each does what a gesture
// does (Feed / Records = let in with that target), so every swipe has a button.
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { brand } from '../theme';
import { font } from '../theme/tokens';

export type Decision = 'block' | 'feed' | 'records' | 'allow' | 'done';

const BUTTONS: { d: Decision; label: string }[] = [
  { d: 'block', label: 'Block' }, { d: 'feed', label: 'Feed' },
  { d: 'records', label: 'Records' }, { d: 'allow', label: 'Let in' },
];

/** `primary`: the suggested let-in (F5) is the filled button; default Let in. */
export function DeckActions({ onDecide, disabled, primary = 'allow' }: { onDecide: (d: Decision) => void; disabled?: boolean; primary?: Decision }) {
  const pal = usePalette();
  // F5: a sender suggested to Done gets a Done button (the filled one) in place of Records
  const buttons = primary === 'done' ? BUTTONS.map((b) => (b.d === 'records' ? { d: 'done' as const, label: 'Done' } : b)) : BUTTONS;
  return (
    <View style={s.row}>
      {buttons.map(({ d, label }) => {
        const isPrimary = d === primary;
        const color = isPrimary ? brand.ink : d === 'block' ? pal.bad : pal.fg;
        return (
          <Pressable
            key={d}
            disabled={disabled}
            onPress={() => onDecide(d)}
            accessibilityRole="button"
            accessibilityLabel={d === 'feed' ? 'Let in to Feed' : d === 'records' ? 'Let in to Records' : d === 'done' ? 'Let in to Done' : label}
            style={({ pressed }) => [
              s.btn,
              isPrimary ? { backgroundColor: brand.lime, flex: 1.4 } : { borderColor: pal.line2, borderWidth: 1 },
              { opacity: disabled ? 0.4 : pressed ? 0.7 : 1 },
            ]}
          >
            <Text style={[s.text, { color }]}>{label}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

/** runOps label and screen op for a decision. */
export function decisionOp(d: Decision, addr: string) {
  switch (d) {
    case 'block': return { label: 'Blocked', op: { op: 'screen' as const, addr, decision: 'block' as const } };
    case 'feed': return { label: 'To Feed', op: { op: 'screen' as const, addr, decision: 'allow' as const, target: 'feed' as const } };
    case 'done': return { label: 'To Done', op: { op: 'screen' as const, addr, decision: 'allow' as const, target: 'done' as const } };
    case 'records': return { label: 'To Records', op: { op: 'screen' as const, addr, decision: 'allow' as const, target: 'paper-trail' as const } };
    default: return { label: 'Let in', op: { op: 'screen' as const, addr, decision: 'allow' as const, target: 'needs-answer' as const } };
  }
}

const s = StyleSheet.create({
  row: { flexDirection: 'row', gap: 8 },
  btn: { flex: 1, minHeight: 52, borderRadius: 14, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 6 },
  text: { fontFamily: font.sansSemi, fontSize: 15 },
});
