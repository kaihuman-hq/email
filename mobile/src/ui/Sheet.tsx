// A simple bottom sheet: backdrop fade + spring rise; tap the backdrop or the grabber to close.
// Floats 8 pt off the screen edges, 20 pt radius (a card). Reduce Motion: fades only.
import { useEffect, useState } from 'react';
import { Modal, Pressable, ScrollView, StyleSheet, View, useWindowDimensions } from 'react-native';
import Animated, { runOnJS, useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { gutter, softSpring, useTheme } from '../theme';
import { T } from './T';

export function Sheet({ visible, onClose, title, children }: {
  visible: boolean; onClose: () => void; title?: string; children: React.ReactNode;
}) {
  const { c, scheme, reduceMotion } = useTheme();
  const insets = useSafeAreaInsets();
  const { height } = useWindowDimensions();
  const [mounted, setMounted] = useState(visible);
  const p = useSharedValue(0);

  useEffect(() => {
    if (visible) {
      setMounted(true);
      p.value = reduceMotion ? withTiming(1, { duration: 180 }) : withSpring(1, softSpring);
    } else if (mounted) {
      p.value = withTiming(0, { duration: 180 }, (fin) => { if (fin) runOnJS(setMounted)(false); });
    }
  }, [visible]); // eslint-disable-line react-hooks/exhaustive-deps

  const back = useAnimatedStyle(() => ({ opacity: p.value }));
  const sheet = useAnimatedStyle(() => reduceMotion
    ? { opacity: p.value }
    : { transform: [{ translateY: (1 - p.value) * 420 }], opacity: Math.min(1, p.value * 3) });

  if (!mounted) return null;
  return (
    <Modal transparent visible animationType="none" onRequestClose={onClose} statusBarTranslucent>
      <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: c.scrim }, back]}>
        <Pressable style={StyleSheet.absoluteFill} onPress={onClose} accessibilityLabel="Close" />
      </Animated.View>
      <View pointerEvents="box-none" style={{ flex: 1, justifyContent: 'flex-end' }}>
        <Animated.View accessibilityViewIsModal style={[{
          marginHorizontal: 8, marginBottom: insets.bottom + 8, maxHeight: height * 0.86,
          borderRadius: 20, backgroundColor: c.card, overflow: 'hidden',
          borderWidth: scheme === 'dark' ? 1 : 0, borderColor: c.edge,
        }, sheet]}>
          <Pressable onPress={onClose} accessibilityLabel="Close" style={{ alignItems: 'center', paddingTop: 10, paddingBottom: title ? 4 : 10 }}>
            <View style={{ width: 36, height: 4, borderRadius: 4, backgroundColor: c.line2 }} />
          </Pressable>
          {title ? <T v="headline" style={{ paddingHorizontal: gutter, paddingTop: 8, paddingBottom: 10 }}>{title}</T> : null}
          <ScrollView bounces={false} contentContainerStyle={{ paddingBottom: 12 }}>{children}</ScrollView>
        </Animated.View>
      </View>
    </Modal>
  );
}

/** One tappable line in a sheet: label, optional muted value at the right. */
export function SheetItem({ label, value, onPress, selected, danger, sub }: {
  label: string; value?: string; onPress?: () => void; selected?: boolean; danger?: boolean; sub?: string;
}) {
  const { c, fontScale } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityState={{ selected }}
      style={({ pressed }) => ({ minHeight: 52 * Math.max(1, fontScale * 0.9), paddingHorizontal: gutter, paddingVertical: 10,
        flexDirection: 'row', alignItems: 'center', gap: 12, backgroundColor: pressed ? c.line : 'transparent' })}>
      <View style={{ width: 6, height: 6, borderRadius: 6, backgroundColor: selected ? c.acc : 'transparent' }} />
      <View style={{ flex: 1 }}>
        <T v="ui" weight={selected ? 'semi' : 'medium'} c={danger ? 'bad' : 'fg'}>{label}</T>
        {sub ? <T v="meta" c="mut">{sub}</T> : null}
      </View>
      {value ? <T v="meta" c="mut">{value}</T> : null}
    </Pressable>
  );
}
