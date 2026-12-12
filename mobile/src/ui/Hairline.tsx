import { StyleSheet, View } from 'react-native';
import { useTheme } from '../theme';

/** A hairline rule, optionally inset from the left (to line up with the text after a tile). */
export function Hairline({ inset = 0, right = 0, strong }: { inset?: number; right?: number; strong?: boolean }) {
  const { c } = useTheme();
  return <View style={{ height: StyleSheet.hairlineWidth, marginLeft: inset, marginRight: right, backgroundColor: strong ? c.line2 : c.line }} />;
}
