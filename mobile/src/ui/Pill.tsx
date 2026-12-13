// Bare pill: an ink capsule with a message and one action ("Done · Undo"). WP-M2 places and times it.
import { Pressable, View } from 'react-native';
import { useTheme } from '../theme';
import { T } from './T';

export function Pill({ text, action, onAction }: { text: string; action?: string; onAction?: () => void }) {
  const { c } = useTheme();
  return (
    <View accessibilityLiveRegion="polite" style={{ flexDirection: 'row', alignItems: 'center', alignSelf: 'center',
      minHeight: 44, borderRadius: 999, backgroundColor: c.fg, paddingLeft: 20, paddingRight: action ? 6 : 20, gap: 6 }}>
      <T v="ui" style={{ color: c.bg }}>{text}</T>
      {action ? (
        <Pressable onPress={onAction} accessibilityRole="button" hitSlop={8}
          style={({ pressed }) => ({ paddingHorizontal: 14, paddingVertical: 8, borderRadius: 999, opacity: pressed ? 0.6 : 1 })}>
          <T v="ui" weight="semi" style={{ color: c.accSub }}>{action}</T>
        </Pressable>
      ) : null}
    </View>
  );
}
