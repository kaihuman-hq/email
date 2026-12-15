// Card: a soft grouped surface. 22 pt radius; light: white with a faint edge and a soft shadow, dark: a
// lighter grey with no edge.
// Title in the sans with an optional count chip; an optional footer link.
import { Pressable, StyleSheet, View, type ViewStyle } from 'react-native';
import { gutter, lift, useTheme } from '../theme';
import { T } from './T';

export function Card({ title, aside, footer, onFooter, children, style, onPressTitle }: {
  title?: string; aside?: string; footer?: string; onFooter?: () => void; children?: React.ReactNode;
  style?: ViewStyle; onPressTitle?: () => void;
}) {
  const { c, scheme } = useTheme();
  return (
    <View style={[{
      borderRadius: 22, backgroundColor: c.card,
      borderWidth: scheme === 'dark' ? 0 : StyleSheet.hairlineWidth * 2, borderColor: c.edge,
      ...(scheme === 'dark' ? {} : lift(c, 1)),
    }, style]}>
      <View style={{ borderRadius: 21, overflow: 'hidden' }}>
        {title ? (
          <Pressable disabled={!onPressTitle} onPress={onPressTitle} accessibilityRole={onPressTitle ? 'button' : 'header'}
            style={{ flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: gutter - 4, paddingTop: 18, paddingBottom: 4 }}>
            <T v="headline" style={{ flex: 1 }}>{title}</T>
            {aside ? (
              <View style={{ minWidth: 26, paddingHorizontal: 8, height: 22, borderRadius: 11, backgroundColor: c.paper2,
                alignItems: 'center', justifyContent: 'center' }}>
                <T v="time" c="fg2" weight="medium">{aside}</T>
              </View>
            ) : null}
          </Pressable>
        ) : null}
        {children}
        {footer ? (
          <Pressable onPress={onFooter} accessibilityRole="button"
            style={({ pressed }) => ({ paddingHorizontal: gutter - 4, paddingVertical: 14, opacity: pressed ? 0.6 : 1,
              borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line, flexDirection: 'row', alignItems: 'center' })}>
            <T v="meta" weight="medium" c="fg2" style={{ flex: 1 }}>{footer}</T>
            <T v="meta" c="mut">→</T>
          </Pressable>
        ) : null}
      </View>
    </View>
  );
}
