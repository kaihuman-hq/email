// Top action space: a round glass back button (or a custom left slot), an optional small title, the
// screen's actions grouped in a glass pill at the right. Big titles live in the content (ScreenTitle).
// Main screens put it inside their scroll content (TopActions.tsx), so it scrolls away.
import { Pressable, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { gutter, useTheme } from '../theme';
import { GlassButton, GlassPill } from './Glass';
import { Icon } from './Icon';
import { T } from './T';

export function IconButton({ icon, label, onPress, color, testID }: {
  icon: Parameters<typeof Icon>[0]['name']; label: string; onPress?: () => void; color?: string; testID?: string;
}) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={label} hitSlop={6} testID={testID}
      style={({ pressed }) => ({ width: 42, height: 42, borderRadius: 42, alignItems: 'center', justifyContent: 'center',
        opacity: pressed ? 0.55 : 1 })}>
      <Icon name={icon} color={color ?? c.fg} size={19} stroke={1.6} />
    </Pressable>
  );
}

export function Bar({ onBack, left, title, right, backLabel = 'Back' }: {
  onBack?: () => void; left?: React.ReactNode; title?: React.ReactNode; right?: React.ReactNode; backLabel?: string;
}) {
  const insets = useSafeAreaInsets();
  return (
    <View style={{ paddingTop: insets.top + 6, paddingHorizontal: gutter - 6, paddingBottom: 6 }}>
      <View style={{ minHeight: 52, flexDirection: 'row', alignItems: 'center' }}>
        {left ?? (onBack ? <GlassButton icon="back" label={backLabel} onPress={onBack} /> : <View style={{ width: 12 }} />)}
        <View style={{ flex: 1, paddingHorizontal: 10 }}>
          {typeof title === 'string' ? <T v="ui" weight="semi" numberOfLines={1}>{title}</T> : title}
        </View>
        {right ? <GlassPill>{right}</GlassPill> : null}
      </View>
    </View>
  );
}
