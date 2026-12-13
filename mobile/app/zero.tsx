// Zero (R2 3.8): paper, a ring that closes in one stroke around the streak's day count (serif,
// big), a soft halo once it closes, serif "Zero.", the last seven days as dots (the streak's
// tail: the API gives streak / best, no history), one muted fact and one button back to Today.
// Ticks the local day; shown once per day (zero-day.ts). Shared values only (no `entering=` on
// web); Reduce Motion = fades, the ring is drawn closed.
import { useCallback, useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import Animated, { Easing, useAnimatedStyle, useSharedValue, withDelay, withTiming, type SharedValue } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Home } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { hideSlot } from '../src/actions/pill';
import { usePalette } from '../src/actions/palette';
import { markZeroShown } from '../src/clear/zero-day';
import { streakDots, streakWords, type DayDot } from '../src/clear/streak-core.ts';
import { Ring } from '../src/gestures/Ring';
import { fade, useReducedMotion } from '../src/gestures/motion';
import { font } from '../src/theme/tokens';
import { formatFuture, localDay } from '../src/when-core.ts';

const RING_MS = 1100;
const RING = 168;
const DOTS_MS = 520;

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
  const halo = useSharedValue(0);
  const word = useSharedValue(0);
  const rest = useSharedValue(0);
  const dots = useSharedValue(0);

  // Zero is its own moment: the last action's pill does not follow onto it (a send undo stays).
  useEffect(() => { hideSlot('action'); }, []);

  // Day tick, then the streak.
  useEffect(() => {
    const now = new Date();
    const day = localDay(now);
    markZeroShown(day);
    api.zeroTick(day).catch(() => {}).then(() => api.home(now.getTimezoneOffset())).then(setHome, () => {})
      .finally(() => { rest.value = withTiming(1, fade); }); // the button shows even without data
  }, [api, rest]);

  const closed = useCallback(() => {
    haptics.success();
    const ease = { easing: Easing.out(Easing.cubic) };
    word.value = withTiming(1, { duration: 480, ...ease });
    halo.value = withTiming(1, { duration: reduce ? 200 : 900, ...ease });
  }, [halo, reduce, word]);

  useEffect(() => {
    if (reduce) { ring.value = 1; closed(); return; }
    ring.value = withTiming(1, { duration: RING_MS, easing: Easing.inOut(Easing.cubic) }, (done) => {
      'worklet';
      if (done) scheduleOnRN(closed);
    });
  }, [reduce, ring, closed]);

  // The dots fill in once the ring has closed and the streak is known.
  useEffect(() => {
    if (!home) return;
    dots.value = reduce ? withTiming(1, fade) : withDelay(RING_MS * 0.8, withTiming(1, { duration: DOTS_MS, easing: Easing.out(Easing.quad) }));
  }, [home, reduce, dots]);

  const wordStyle = useAnimatedStyle(() => ({
    opacity: word.value,
    transform: [{ translateY: reduce ? 0 : (1 - word.value) * 10 }],
  }));
  const numberStyle = useAnimatedStyle(() => ({
    opacity: Math.min(word.value, rest.value),
    transform: [{ scale: reduce ? 1 : 0.94 + 0.06 * word.value }],
  }));
  const haloStyle = useAnimatedStyle(() => ({
    opacity: 0.6 * halo.value,
    transform: [{ scale: reduce ? 1 : 0.82 + 0.18 * halo.value }],
  }));
  const restStyle = useAnimatedStyle(() => ({ opacity: Math.min(word.value, rest.value) }));

  const streak = home?.zero.streak ?? 0;
  const days = home ? streakDots(Math.max(1, streak), new Date()) : [];
  const muted = home ? fact(home, new Date()) : null;

  return (
    <View style={[s.screen, { backgroundColor: pal.bg, paddingTop: insets.top, paddingBottom: insets.bottom + 24 }]}>
      <View style={s.center}>
        <View style={s.ringWrap}>
          <Animated.View style={[s.halo, { backgroundColor: pal.accSub }, haloStyle]} pointerEvents="none" />
          <Ring value={ring} size={RING} stroke={3} color={pal.acc} track={pal.line} />
          <Animated.View style={[StyleSheet.absoluteFill, s.inRing, numberStyle]}>
            {home ? (
              <>
                <Text style={[s.dayLabel, { color: pal.mut }]}>Day</Text>
                <Text style={[s.day, { color: pal.fg }]} accessibilityLabel={`Day ${streak}`}>{streak}</Text>
              </>
            ) : null}
          </Animated.View>
        </View>
        <Animated.View style={[s.words, wordStyle]}>
          <Text style={[s.zero, { color: pal.fg }]} accessibilityRole="header">Zero.</Text>
        </Animated.View>
        <Animated.View style={[s.words, restStyle]}>
          {home ? <Text style={[s.line, { color: pal.fg2 }]}>{streakWords(Math.max(1, streak), home.zero.best)}</Text> : null}
          {days.length ? (
            <View style={s.dots} accessibilityLabel={`${days.filter((d) => d.on).length} of the last ${days.length} days at zero`}>
              {days.map((d, i) => <Dot key={i} d={d} i={i} n={days.length} p={dots} />)}
            </View>
          ) : null}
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

/** One day: filled when the streak covers it; today's dot is the accent. Fills in left to right. */
function Dot({ d, i, n, p }: { d: DayDot; i: number; n: number; p: SharedValue<number> }) {
  const pal = usePalette();
  const fill = useAnimatedStyle(() => {
    const t = Math.max(0, Math.min(1, p.value * n - i));
    return { opacity: d.on ? t : 0, transform: [{ scale: d.on ? 0.4 + 0.6 * t : 1 }] };
  });
  return (
    <View style={s.dayCol} accessible={false}>
      <View style={[s.dot, { borderColor: d.on ? (d.today ? pal.acc : pal.fg2) : pal.line2 }]}>
        <Animated.View style={[s.dotFill, { backgroundColor: d.today ? pal.acc : pal.fg2 }, fill]} />
      </View>
      <Text style={[s.dotLabel, { color: d.today ? pal.fg : pal.mut }]}>{d.label}</Text>
    </View>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 32 },
  ringWrap: { width: RING, height: RING, alignItems: 'center', justifyContent: 'center' },
  halo: { position: 'absolute', width: RING + 64, height: RING + 64, borderRadius: (RING + 64) / 2, left: -32, top: -32 },
  inRing: { alignItems: 'center', justifyContent: 'center' },
  dayLabel: { fontFamily: font.sansMedium, fontSize: 11, letterSpacing: 1.6, textTransform: 'uppercase', marginBottom: -2 },
  day: { fontFamily: font.serif, fontSize: 72, lineHeight: 80, letterSpacing: -1.5, fontVariant: ['tabular-nums'] },
  words: { alignItems: 'center' },
  zero: { fontFamily: font.serif, fontSize: 52, lineHeight: 60, marginTop: 30 },
  line: { fontFamily: font.sansMedium, fontSize: 15, marginTop: 6, fontVariant: ['tabular-nums'] },
  dots: { flexDirection: 'row', gap: 14, marginTop: 22 },
  dayCol: { alignItems: 'center', gap: 6 },
  dot: { width: 12, height: 12, borderRadius: 6, borderWidth: 1.5, alignItems: 'center', justifyContent: 'center', overflow: 'hidden' },
  dotFill: { width: 12, height: 12, borderRadius: 6 },
  dotLabel: { fontFamily: font.sansMedium, fontSize: 11 },
  fact: { fontFamily: font.sans, fontSize: 14, marginTop: 22, textAlign: 'center' },
  foot: { paddingHorizontal: 24 },
  button: { minHeight: 52, borderRadius: 14, borderWidth: 1, alignItems: 'center', justifyContent: 'center' },
  buttonText: { fontFamily: font.sansSemi, fontSize: 16 },
});
