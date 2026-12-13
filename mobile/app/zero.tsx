// Zero (R2 3.8): paper, a ring that closes in one stroke, serif "Zero.", the streak, one muted
// fact and one button back to Today. Ticks the local day; shown once per day (zero-day.ts).
import { useCallback, useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import Animated, { Easing, useAnimatedStyle, useSharedValue, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Home } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { hideSlot } from '../src/actions/pill';
import { usePalette } from '../src/actions/palette';
import { markZeroShown } from '../src/clear/zero-day';
import { Ring } from '../src/gestures/Ring';
import { fade, useReducedMotion } from '../src/gestures/motion';
import { font } from '../src/theme/tokens';
import { formatFuture, localDay } from '../src/when-core.ts';

const RING_MS = 900;

function fact(home: Home, now: Date): string | null {
  if (home.next_wake) return `Next snooze wakes ${formatFuture(new Date(home.next_wake * 1000), now)}`;
  const feed = home.counts['feed']?.unread ?? 0;
  return feed > 0 ? `Feed has ${feed} to read` : null;
}

export default function ZeroScreen() {
  const api = useApi();
  const pal = usePalette();
  const insets = useSafeAreaInsets();
  const reduce = useReducedMotion();
  const [home, setHome] = useState<Home | null>(null);
  const ring = useSharedValue(reduce ? 1 : 0);
  const word = useSharedValue(0);
  const rest = useSharedValue(0);

  // Day tick, then the streak.
  // Zero is its own moment: the last action's pill does not follow onto it (a send undo stays).
  useEffect(() => { hideSlot('action'); }, []);

  useEffect(() => {
    const now = new Date();
    const day = localDay(now);
    markZeroShown(day);
    api.zeroTick(day).catch(() => {}).then(() => api.home(now.getTimezoneOffset())).then(setHome, () => {})
      .finally(() => { rest.value = withTiming(1, fade); }); // the button shows even without data
  }, [api, rest]);

  const closed = useCallback(() => {
    haptics.success();
    word.value = withTiming(1, { duration: 420, easing: Easing.out(Easing.cubic) });
  }, [word]);

  useEffect(() => {
    if (reduce) { ring.value = 1; closed(); return; }
    ring.value = withTiming(1, { duration: RING_MS, easing: Easing.out(Easing.cubic) }, (done) => {
      'worklet';
      if (done) scheduleOnRN(closed);
    });
  }, [reduce, ring, closed]);

  const wordStyle = useAnimatedStyle(() => ({
    opacity: word.value,
    transform: [{ translateY: reduce ? 0 : (1 - word.value) * 10 }],
  }));
  const restStyle = useAnimatedStyle(() => ({ opacity: Math.min(word.value, rest.value) }));

  const line = home ? `Day ${home.zero.streak} · best ${home.zero.best}` : '';
  const muted = home ? fact(home, new Date()) : null;

  return (
    <View style={[s.screen, { backgroundColor: pal.bg, paddingTop: insets.top, paddingBottom: insets.bottom + 24 }]}>
      <View style={s.center}>
        <Ring value={ring} size={112} stroke={2.5} color={pal.acc} track={pal.line} />
        <Animated.View style={[s.words, wordStyle]}>
          <Text style={[s.zero, { color: pal.fg }]} accessibilityRole="header">Zero.</Text>
        </Animated.View>
        <Animated.View style={[s.words, restStyle]}>
          <Text style={[s.line, { color: pal.fg2 }]}>{line}</Text>
          {muted ? <Text style={[s.fact, { color: pal.mut }]}>{muted}</Text> : null}
        </Animated.View>
      </View>
      <Animated.View style={[s.foot, restStyle]}>
        <Pressable
          onPress={() => router.replace('/today')}
          accessibilityRole="button"
          accessibilityLabel="Back to Today"
          style={({ pressed }) => [s.button, { borderColor: pal.line2, opacity: pressed ? 0.7 : 1 }]}
        >
          <Text style={[s.buttonText, { color: pal.fg }]}>Back to Today</Text>
        </Pressable>
      </Animated.View>
    </View>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 32 },
  words: { alignItems: 'center' },
  zero: { fontFamily: font.serif, fontSize: 56, lineHeight: 64, marginTop: 28 },
  line: { fontFamily: font.sansMedium, fontSize: 16, marginTop: 8, fontVariant: ['tabular-nums'] },
  fact: { fontFamily: font.sans, fontSize: 15, marginTop: 6, textAlign: 'center' },
  foot: { paddingHorizontal: 24 },
  button: { minHeight: 52, borderRadius: 14, borderWidth: 1, alignItems: 'center', justifyContent: 'center' },
  buttonText: { fontFamily: font.sansSemi, fontSize: 16 },
});
