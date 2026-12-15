// A sheet row that takes its own screen-reader label (SheetRow builds one from label + sub):
// thread actions ("Muted, on"), Delete in… (long dates). Wraps under Dynamic Type (minHeight only).
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { font } from '../theme/tokens';

export interface ActionRowProps {
  label: string;
  a11y?: string;
  sub?: string;
  danger?: boolean;
  /** Armed confirm step: the row is tinted and says what the next tap does. */
  armed?: boolean;
  onPress: () => void;
}

export function ActionRow({ label, a11y, sub, danger, armed, onPress }: ActionRowProps) {
  const pal = usePalette();
  const color = danger ? pal.bad : pal.fg;
  return (
    <Pressable
      onPress={onPress}
      accessibilityRole="button"
      accessibilityLabel={a11y ?? (sub ? `${label}, ${sub}` : label)}
      style={({ pressed }) => [s.row, {
        borderBottomColor: pal.line,
        backgroundColor: armed ? pal.warnBg : pressed ? pal.pane : 'transparent',
      }]}
    >
      <View style={s.flex}>
        <Text style={[s.label, { color: armed ? pal.warn : color }]}>{label}</Text>
        {sub ? <Text style={[s.sub, { color: pal.mut }]}>{sub}</Text> : null}
      </View>
    </Pressable>
  );
}

const s = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', minHeight: 52, paddingVertical: 10, paddingHorizontal: 4, borderBottomWidth: StyleSheet.hairlineWidth },
  flex: { flex: 1 },
  label: { fontFamily: font.sansMedium, fontSize: 17 },
  sub: { fontFamily: font.sans, fontSize: 13, marginTop: 2 },
});
