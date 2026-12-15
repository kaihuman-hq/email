// Top action space: back (chevron) or a custom left slot, a title (text or node), actions at the
// right. Paper, no box. Main screens put it inside their scroll content (TopActions.tsx), so it
// scrolls away with the content and is only there at the top.
import { Pressable, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { gutter, useTheme } from '../theme';
import { Icon } from './Icon';
import { T } from './T';

export function IconButton({ icon, label, onPress, color }: { icon: Parameters<typeof Icon>[0]['name']; label: string; onPress?: () => void; color?: string }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={label} hitSlop={6}
      style={({ pressed }) => ({ width: 44, height: 44, borderRadius: 44, alignItems: 'center', justifyContent: 'center',
        backgroundColor: pressed ? c.line : 'transparent' })}>
      <Icon name={icon} color={color ?? c.fg} size={18} />
    </Pressable>
  );
}

export function Bar({ onBack, left, title, right, backLabel = 'Back' }: {
  onBack?: () => void; left?: React.ReactNode; title?: React.ReactNode; right?: React.ReactNode; backLabel?: string;
}) {
  const insets = useSafeAreaInsets();
  return (
    <View style={{ paddingTop: insets.top, paddingHorizontal: gutter - 12 }}>
      <View style={{ minHeight: 52, flexDirection: 'row', alignItems: 'center' }}>
        {left ?? (onBack ? <IconButton icon="back" label={backLabel} onPress={onBack} /> : <View style={{ width: 12 }} />)}
        <View style={{ flex: 1, paddingHorizontal: 4 }}>
          {typeof title === 'string' ? <T v="ui" weight="semi" numberOfLines={1}>{title}</T> : title}
        </View>
        {right}
      </View>
    </View>
  );
}
