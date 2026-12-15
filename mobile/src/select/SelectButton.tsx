// "Select" text button for the top action space (right slot); the caller hides it while selecting
// or on an empty list.
import { Pressable, Text } from 'react-native';
import { usePalette } from '../actions/palette';
import { font, space } from '../theme/tokens';

export function SelectButton({ onPress }: { onPress: () => void }) {
  const p = usePalette();
  return (
    <Pressable accessibilityRole="button" accessibilityLabel="Select" onPress={onPress} hitSlop={6}
      style={({ pressed }) => ({ minHeight: 44, justifyContent: 'center', paddingHorizontal: space.m, opacity: pressed ? 0.6 : 1 })}>
      <Text style={{ color: p.accText, fontFamily: font.sansMedium, fontSize: 16 }}>Select</Text>
    </Pressable>
  );
}
