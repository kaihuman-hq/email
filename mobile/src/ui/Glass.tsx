// Floating glass controls (the iOS reference look): a round button and a pill that groups icon buttons.
// iOS 26: GlassView when the API is there, else blurred paper; web / Android: a soft filled surface
// with a faint edge and a lift.
import { Platform, Pressable, StyleSheet, View, type ViewStyle } from 'react-native';
import { BlurView } from 'expo-blur';
import { GlassView, isGlassEffectAPIAvailable } from 'expo-glass-effect';
import { lift, useTheme } from '../theme';
import { Icon, type IconName } from './Icon';

const glass = Platform.OS === 'ios' && isGlassEffectAPIAvailable();

/** Size of the round glass button and the height of a glass pill. */
export const GLASS = 48;

export function GlassSurface({ style, children }: { style: ViewStyle; children?: React.ReactNode }) {
  const { c, scheme } = useTheme();
  const edge = { borderWidth: StyleSheet.hairlineWidth * 2, borderColor: scheme === 'dark' ? c.line2 : c.edge };
  if (glass) return <GlassView glassEffectStyle="regular" style={[style, { overflow: 'hidden' }]}>{children}</GlassView>;
  if (Platform.OS === 'ios') {
    return (
      <BlurView intensity={60} tint={scheme === 'dark' ? 'dark' : 'light'} style={[style, edge, { overflow: 'hidden' }]}>
        {children}
      </BlurView>
    );
  }
  return <View style={[style, edge, lift(c, 2), { backgroundColor: c.dock }]}>{children}</View>;
}

/** Round glass button with one glyph (menu, back). */
export function GlassButton({ icon, label, onPress, testID }: { icon: IconName; label: string; onPress?: () => void; testID?: string }) {
  const { c } = useTheme();
  return (
    <GlassSurface style={{ width: GLASS, height: GLASS, borderRadius: GLASS }}>
      <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={label} testID={testID} hitSlop={4}
        style={({ pressed }) => ({ width: GLASS, height: GLASS, borderRadius: GLASS, alignItems: 'center', justifyContent: 'center',
          opacity: pressed ? 0.55 : 1 })}>
        <Icon name={icon} color={c.fg} size={20} stroke={1.7} />
      </Pressable>
    </GlassSurface>
  );
}

/** Glass pill around a row of icon buttons (search + the screen's actions). */
export function GlassPill({ children }: { children: React.ReactNode }) {
  return (
    <GlassSurface style={{ height: GLASS, borderRadius: GLASS, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 4 }}>
      {children}
    </GlassSurface>
  );
}
