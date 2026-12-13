// Buttons: accent (filled, the one call to action), ink (hairline outline), plain (text only).
import { Pressable, View, type ViewStyle } from 'react-native';
import { useTheme } from '../theme';
import { T } from './T';

export function Button({ label, onPress, kind = 'ink', disabled, style, left, wide, accessibilityLabel }: {
  label: string; onPress?: () => void; kind?: 'accent' | 'ink' | 'plain' | 'danger'; disabled?: boolean;
  style?: ViewStyle; left?: React.ReactNode; wide?: boolean; accessibilityLabel?: string;
}) {
  const { c, fontScale } = useTheme();
  const fg = kind === 'accent' ? c.onAcc : kind === 'danger' ? c.bad : kind === 'plain' ? c.accText : c.fg;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={accessibilityLabel ?? label}
      accessibilityState={{ disabled }}
      disabled={disabled}
      onPress={onPress}
      style={({ pressed }) => [{
        minHeight: Math.max(48, 48 * Math.min(fontScale, 1.6)), paddingHorizontal: kind === 'plain' ? 8 : 22,
        borderRadius: 999, alignItems: 'center', justifyContent: 'center', flexDirection: 'row', gap: 8,
        backgroundColor: kind === 'accent' ? c.acc : 'transparent',
        borderWidth: kind === 'ink' || kind === 'danger' ? 1 : 0, borderColor: kind === 'danger' ? c.bad : c.line2,
        opacity: disabled ? 0.4 : pressed ? 0.72 : 1,
        alignSelf: wide ? 'stretch' : undefined,
      }, style]}>
      {left ? <View>{left}</View> : null}
      <T v="ui" style={{ color: fg }}>{label}</T>
    </Pressable>
  );
}
