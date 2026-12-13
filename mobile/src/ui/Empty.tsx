// Empty state: a small ink mark, a serif sentence, a quiet line or two, at most one button.
import { View } from 'react-native';
import Animated from 'react-native-reanimated';
import { enter, useTheme } from '../theme';
import { Button } from './Button';
import { T } from './T';

export function Empty({ title, lines = [], action, onAction }: {
  title: string; lines?: string[]; action?: string; onAction?: () => void;
}) {
  const { reduceMotion, c } = useTheme();
  return (
    <Animated.View entering={enter(reduceMotion)} style={{ alignItems: 'center', paddingHorizontal: 40, paddingVertical: 56, gap: 10 }}>
      <View style={{ flexDirection: 'row', gap: 6, marginBottom: 16 }}>
        <View style={{ width: 5, height: 5, borderRadius: 3, backgroundColor: c.line2 }} />
        <View style={{ width: 5, height: 5, borderRadius: 3, backgroundColor: c.mark, opacity: 0.8 }} />
        <View style={{ width: 5, height: 5, borderRadius: 3, backgroundColor: c.line2 }} />
      </View>
      <T v="title" center>{title}</T>
      {lines.map((l) => <T key={l} v="lede" c="mut" center style={{ fontSize: 17, lineHeight: 24 }}>{l}</T>)}
      {action ? <Button label={action} onPress={onAction} style={{ marginTop: 18 }} /> : null}
    </Animated.View>
  );
}
