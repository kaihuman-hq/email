// Big screen title in the scroll content (the Mail pattern): optional small line above, the big sans title, an optional
// line under it. Every screen uses it; the top Bar keeps only Back and actions. `onPress` makes the title a
// button (Mail: choose another view).
import { Pressable, View } from 'react-native';
import { gutter } from '../theme';
import { T } from './T';

export function ScreenTitle({ title, eyebrow, sub, onPress, pressLabel, lines = 2 }: {
  title: string; eyebrow?: string; sub?: React.ReactNode; onPress?: () => void; pressLabel?: string; lines?: number;
}) {
  const text = (
    <T v="display" accessibilityRole={onPress ? undefined : 'header'} numberOfLines={lines}
      >{title}</T>
  );
  return (
    <View style={{ paddingHorizontal: gutter, paddingTop: 10, paddingBottom: 16, gap: 2 }}>
      {eyebrow ? <T v="eyebrow" c="mut">{eyebrow}</T> : null}
      {onPress ? (
        <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={pressLabel ?? title}
          style={({ pressed }) => ({ alignSelf: 'flex-start', opacity: pressed ? 0.6 : 1 })}>{text}</Pressable>
      ) : text}
      {typeof sub === 'string' ? <T v="meta" c="mut" style={{ marginTop: 4 }}>{sub}</T> : sub ? <View style={{ marginTop: 4 }}>{sub}</View> : null}
    </View>
  );
}
