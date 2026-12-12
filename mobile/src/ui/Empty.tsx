// Empty state: a serif sentence, a quiet line or two, at most one button.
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
      <View style={{ width: 28, height: 1, backgroundColor: c.line2, marginBottom: 14 }} />
      <T v="title" center>{title}</T>
      {lines.map((l) => <T key={l} v="meta" c="mut" center>{l}</T>)}
      {action ? <Button label={action} onPress={onAction} style={{ marginTop: 18 }} /> : null}
    </Animated.View>
  );
}
