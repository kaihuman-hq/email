// Shared sheet base: scrim + a card that rises with `rise`, drag down (or tap the scrim) closes.
// Rendered in place as an absolute overlay (no Modal), so put it last in the screen's root view.
// Reduce Motion: fades only. Web: same, without the drag.
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import { Platform, Pressable, StyleSheet, Text, View, useColorScheme, useWindowDimensions } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { usePalette } from '../actions/palette';
import { fade, rise, settle, useReducedMotion } from '../gestures/motion';
import { brand } from '../theme';
import { font, radius } from '../theme/tokens';

export interface BottomSheetProps {
  open: boolean;
  onClose: () => void;
  /** Serif title at the top of the card. */
  title?: string;
  /** Screen-reader name of the sheet. */
  label?: string;
  children: ReactNode;
}

export function BottomSheet({ open, onClose, title, label, children }: BottomSheetProps) {
  const pal = usePalette();
  const insets = useSafeAreaInsets();
  const reduce = useReducedMotion();
  const dark = useColorScheme() === 'dark';
  const { height } = useWindowDimensions();
  const [mounted, setMounted] = useState(open);
  const y = useSharedValue(height);
  const scrim = useSharedValue(0);

  useEffect(() => {
    if (open) {
      setMounted(true);
      if (reduce) { y.value = 0; scrim.value = withTiming(1, fade); return; }
      y.value = height;
      y.value = withSpring(0, rise);
      scrim.value = withTiming(1, fade);
      return;
    }
    const gone = () => setMounted(false);
    scrim.value = withTiming(0, fade, (done) => { 'worklet'; if (done) scheduleOnRN(gone); });
    if (!reduce) y.value = withTiming(Math.min(height, 520), fade);
  }, [open, reduce, height, y, scrim]);

  const close = useCallback(() => onClose(), [onClose]);

  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    enabled: Platform.OS !== 'web',
    activeOffsetY: 8,
    failOffsetX: [-20, 20],
    onUpdate: (e) => { 'worklet'; y.value = e.translationY > 0 ? e.translationY : e.translationY * 0.12; },
    onDeactivate: (e) => {
      'worklet';
      if (e.translationY > 90 || e.velocityY > 800) scheduleOnRN(close);
      else y.value = withSpring(0, settle);
    },
  }), [close, y]));

  const scrimStyle = useAnimatedStyle(() => ({ opacity: scrim.value }));
  const cardStyle = useAnimatedStyle(() => ({
    transform: [{ translateY: reduce ? 0 : Math.max(-24, y.value) }],
    opacity: reduce ? scrim.value : 1,
  }));

  if (!mounted) return null;
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents={open ? 'auto' : 'none'}>
      <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: pal.scrim }, scrimStyle]}>
        <Pressable style={StyleSheet.absoluteFill} onPress={onClose} accessibilityRole="button" accessibilityLabel="Close" />
      </Animated.View>
      <GestureDetector gesture={pan}>
        <Animated.View
          accessibilityViewIsModal
          accessibilityLabel={label ?? title}
          style={[
            s.card,
            { backgroundColor: pal.card, paddingBottom: insets.bottom + 12 },
            dark ? { borderColor: pal.line2, borderTopWidth: 1 } : null,
            cardStyle,
          ]}
        >
          <View style={[s.grip, { backgroundColor: pal.line2 }]} />
          {title ? <Text style={[s.title, { color: pal.fg }]} accessibilityRole="header">{title}</Text> : null}
          {children}
        </Animated.View>
      </GestureDetector>
    </View>
  );
}

const s = StyleSheet.create({
  card: {
    position: 'absolute', left: 0, right: 0, bottom: 0,
    borderTopLeftRadius: radius.card, borderTopRightRadius: radius.card,
    paddingHorizontal: 20, paddingTop: 8,
  },
  grip: { width: 36, height: 4, borderRadius: 2, alignSelf: 'center', marginBottom: 12 },
  title: { fontFamily: font.serif, fontSize: 24, marginBottom: 8 },
});

export interface SheetRowProps {
  label: string;
  sub?: string;
  right?: string;
  /** Bold right text (an unread count). */
  strong?: boolean;
  danger?: boolean;
  current?: boolean;
  onPress: () => void;
}

/** One tappable line in a sheet: label, optional muted line under it, optional count at the right. */
export function SheetRow({ label, sub, right, strong, danger, current, onPress }: SheetRowProps) {
  const pal = usePalette();
  return (
    <Pressable
      onPress={onPress}
      accessibilityRole="button"
      accessibilityLabel={sub ? `${label}, ${sub}` : right ? `${label}, ${right}` : label}
      accessibilityState={{ selected: !!current }}
      style={({ pressed }) => [r.row, { borderBottomColor: pal.line, backgroundColor: pressed ? pal.pane : 'transparent' }]}
    >
      <View style={r.flex}>
        <Text style={[r.label, { color: danger ? pal.bad : current ? pal.accText : pal.fg }]}>{label}</Text>
        {sub ? <Text style={[r.sub, { color: pal.mut }]}>{sub}</Text> : null}
      </View>
      {right ? <Text style={[r.right, { color: strong ? pal.fg : pal.mut, fontFamily: strong ? font.sansSemi : font.sans }]}>{right}</Text> : null}
    </Pressable>
  );
}

/** A wide button at the foot of a sheet. */
export function SheetButton({ label, onPress, primary }: { label: string; onPress: () => void; primary?: boolean }) {
  const pal = usePalette();
  return (
    <Pressable
      onPress={onPress}
      accessibilityRole="button"
      accessibilityLabel={label}
      style={({ pressed }) => [
        r.button,
        primary ? { backgroundColor: brand.lime } : { borderColor: pal.line2, borderWidth: 1 },
        { opacity: pressed ? 0.75 : 1 },
      ]}
    >
      <Text style={[r.buttonText, { color: primary ? brand.ink : pal.fg }]}>{label}</Text>
    </Pressable>
  );
}

const r = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', minHeight: 56, paddingVertical: 10, borderBottomWidth: StyleSheet.hairlineWidth },
  flex: { flex: 1 },
  label: { fontFamily: font.sansMedium, fontSize: 17 },
  sub: { fontFamily: font.sans, fontSize: 13, marginTop: 2 },
  right: { fontSize: 15, marginLeft: 12, fontVariant: ['tabular-nums'] },
  button: { flex: 1, minHeight: 52, borderRadius: 14, alignItems: 'center', justifyContent: 'center' },
  buttonText: { fontFamily: font.sansSemi, fontSize: 16 },
});
