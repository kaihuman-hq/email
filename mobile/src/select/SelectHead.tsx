// "Select" text button, right-aligned under a list header; hidden while selecting or on an empty list.
import { Pressable, Text, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { font, space } from '../theme/tokens';

export function SelectHead({ show, onPress }: { show: boolean; onPress: () => void }) {
  const p = usePalette();
  if (!show) return null;
  return (
    <View style={{ alignItems: 'flex-end', paddingHorizontal: space.l }}>
      <Pressable accessibilityRole="button" accessibilityLabel="Select" onPress={onPress}
        style={{ minHeight: 36, justifyContent: 'center', paddingHorizontal: space.xs }}>
        <Text style={{ color: p.accText, fontFamily: font.sansMedium, fontSize: 15 }}>Select</Text>
      </Pressable>
    </View>
  );
}
