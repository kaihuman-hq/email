// Card: 20 pt radius, paper-white; a hairline edge in light (no shadow), a 1 px lighter edge in dark.
import { Pressable, StyleSheet, View, type ViewStyle } from 'react-native';
import { gutter, useTheme } from '../theme';
import { T } from './T';

export function Card({ title, aside, footer, onFooter, children, style, onPressTitle }: {
  title?: string; aside?: string; footer?: string; onFooter?: () => void; children?: React.ReactNode;
  style?: ViewStyle; onPressTitle?: () => void;
}) {
  const { c, scheme } = useTheme();
  return (
    <View style={[{
      borderRadius: 20, backgroundColor: c.card, overflow: 'hidden',
      borderWidth: scheme === 'dark' ? 1 : StyleSheet.hairlineWidth * 2, borderColor: c.edge,
    }, style]}>
      {title ? (
        <Pressable disabled={!onPressTitle} onPress={onPressTitle} accessibilityRole={onPressTitle ? 'button' : 'header'}
          style={{ flexDirection: 'row', alignItems: 'baseline', paddingHorizontal: gutter - 4, paddingTop: 18, paddingBottom: 6 }}>
          <T v="headline" style={{ flex: 1 }}>{title}</T>
          {aside ? <T v="meta" c="mut">{aside}</T> : null}
        </Pressable>
      ) : null}
      {children}
      {footer ? (
        <Pressable onPress={onFooter} accessibilityRole="button"
          style={({ pressed }) => ({ paddingHorizontal: gutter - 4, paddingVertical: 14, opacity: pressed ? 0.6 : 1,
            borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line })}>
          <T v="meta" weight="medium" c="accText">{footer}</T>
        </Pressable>
      ) : null}
    </View>
  );
}
