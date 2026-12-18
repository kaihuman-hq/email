// The pills above the dock (R2 3.1; two slots, plan section 1): the send pill sits above the action
// pill, each its own view: ink on paper, rises with `rise`, fades out, a new pill crossfades in.
// Undo / Retry / sent Undo call run.ts with the pill id. Swipe down dismisses.
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { AccessibilityInfo, Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { Easing, useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { font } from '../theme/tokens';
import { fade, rise, settle, useReducedMotion } from '../gestures/motion';
import { Ring } from '../gestures/Ring';
import { remaining, suggestLabel, type Pill } from './pill-core.ts';
import { hidePill, usePills } from './pill';
import { acceptSuggestion, dismissSuggestion, retryOps, undoOps, undoSend } from './run';
import { usePalette } from './palette';
import { brand } from '../theme';

const SWAP_MS = 90;

export function PillHost() {
  const { action, send } = usePills();
  const insets = useSafeAreaInsets();
  return (
    <View pointerEvents="box-none" style={[s.host, { bottom: insets.bottom + 72 }]}>
      <PillView pill={send} />
      <PillView pill={action} />
    </View>
  );
}

/** One slot's pill with its own animations and dismiss. */
function PillView({ pill }: { pill: Pill | null }) {
  const pal = usePalette();
  const reduce = useReducedMotion();
  const [shown, setShown] = useState<Pill | null>(null);
  const shownRef = useRef<Pill | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const y = useSharedValue(24);
  const op = useSharedValue(0);
  const inner = useSharedValue(1);
  const drag = useSharedValue(0);
  const ring = useSharedValue(1);

  const show = useCallback((p: Pill | null) => { shownRef.current = p; setShown(p); }, []);

  useEffect(() => {
    clearTimeout(timer.current);
    const cur = shownRef.current;
    if (pill && !cur) {
      show(pill);
      drag.value = 0; inner.value = 1;
      y.value = reduce ? 0 : 24;
      if (!reduce) y.value = withSpring(0, rise);
      op.value = withTiming(1, fade);
    } else if (pill && cur && pill.id !== cur.id) {
      inner.value = withTiming(0, { duration: SWAP_MS });
      op.value = withTiming(1, fade); // it may have been fading out
      y.value = reduce ? 0 : withSpring(0, rise);
      timer.current = setTimeout(() => { show(pill); drag.value = withTiming(0, fade); inner.value = withTiming(1, { duration: 140 }); }, SWAP_MS);
    } else if (!pill && cur) {
      op.value = withTiming(0, fade);
      if (!reduce) y.value = withTiming(12, fade);
      timer.current = setTimeout(() => show(null), fade.duration ?? 180);
    }
  }, [pill, reduce, show, drag, inner, op, y]);

  useEffect(() => () => clearTimeout(timer.current), []);

  // VoiceOver: a live region alone is not read on iOS, so announce each new pill.
  const announced = useRef<number | null>(null);
  useEffect(() => {
    if (!pill || announced.current === pill.id) return;
    announced.current = pill.id;
    if (Platform.OS === 'ios') AccessibilityInfo.announceForAccessibility(pill.text);
  }, [pill]);

  // The sent ring drains from now to `until`.
  useEffect(() => {
    if (shown?.kind !== 'sent') return;
    const now = Date.now();
    ring.value = remaining(shown, now);
    ring.value = withTiming(0, { duration: Math.max(0, shown.until - now), easing: Easing.linear });
  }, [shown, ring]);

  const dismiss = useCallback(() => { if (shownRef.current) hidePill(shownRef.current.id); }, []);

  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    activeOffsetY: 8,
    failOffsetX: [-24, 24],
    onUpdate: (e) => { 'worklet'; drag.value = e.translationY > 0 ? e.translationY : e.translationY * 0.15; },
    onDeactivate: (e) => {
      'worklet';
      if (e.translationY > 36 || e.velocityY > 600) scheduleOnRN(dismiss);
      else drag.value = withSpring(0, settle);
    },
  }), [dismiss, drag]));

  const outer = useAnimatedStyle(() => ({
    opacity: op.value * (1 - Math.min(1, Math.max(0, drag.value) / 90)),
    transform: [{ translateY: y.value + drag.value }],
  }));
  const content = useAnimatedStyle(() => ({ opacity: inner.value }));

  if (!shown) return null;
  const p = shown;
  const action = (label: string, onPress: () => void) => (
    <Pressable key={label} onPress={onPress} accessibilityRole="button" accessibilityLabel={label} hitSlop={10} style={s.action}>
      <Text style={[s.actionText, { color: pal.bg }]}>{label}</Text>
    </Pressable>
  );
  const actions: ReactNode[] = [];
  if (p.kind === 'undo' && p.undo?.length) actions.push(action('Undo', () => void undoOps(p.undo!, p.id, p.hidden)));
  if (p.kind === 'sent' && p.outbox) actions.push(action('Undo', () => void undoSend(p.outbox!, p.id)));
  if (p.kind === 'error' && p.retry?.length) actions.push(action('Retry', () => void retryOps(p.retry!, p.id, p.label)));
  if (p.kind === 'error' && p.undo?.length) actions.push(action('Undo', () => void undoOps(p.undo!, p.id, p.hidden)));

  const sug = p.suggest;
  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        style={[s.pill, sug && s.tall, { backgroundColor: pal.fg }, outer]}
        accessibilityLiveRegion="polite"
        accessibilityRole={p.kind === 'error' ? 'alert' : undefined}
      >
        <Animated.View style={[s.row, content]}>
          {p.kind === 'sent' ? <Ring value={ring} size={14} stroke={1.5} color={pal.bg} track={pal.mut} /> : null}
          {p.kind === 'error' ? <View style={[s.dot, { backgroundColor: pal.bad }]} /> : null}
          <Text style={[s.text, { color: pal.bg }]} numberOfLines={2}>{p.text}</Text>
          {actions.length ? <View style={[s.sep, { backgroundColor: pal.mut }]} /> : null}
          {actions}
        </Animated.View>
        {sug ? (
          <Animated.View style={[s.sug, { borderTopColor: pal.mut }, content]} testID="pill-suggest">
            <Text style={[s.sugText, { color: pal.bg }]} numberOfLines={2}>{sug.text}</Text>
            <View style={s.row}>
              {sug.actions.slice(0, 2).map((a, i) => (
                <Pressable key={`${a.id}${a.days ?? ''}${a.to ?? ''}`} onPress={() => void acceptSuggestion(sug, a, p.id)}
                  accessibilityRole="button" accessibilityLabel={i ? `Rule: ${suggestLabel(a, false)}` : `Yes: ${sug.text}`} hitSlop={8}
                  style={[s.chip, i === 0 ? { backgroundColor: brand.lime } : { borderColor: pal.mut, borderWidth: StyleSheet.hairlineWidth * 2 }]}>
                  <Text style={[s.actionText, { color: i === 0 ? brand.ink : pal.bg }]}>{suggestLabel(a, i === 0)}</Text>
                </Pressable>
              ))}
              <Pressable onPress={() => void dismissSuggestion(sug, p.id)} accessibilityRole="button" accessibilityLabel="Not now" hitSlop={8} style={s.chip}>
                <Text style={[s.actionText, { color: pal.bg, opacity: 0.75 }]}>Not now</Text>
              </Pressable>
            </View>
          </Animated.View>
        ) : null}
      </Animated.View>
    </GestureDetector>
  );
}

const s = StyleSheet.create({
  host: { position: 'absolute', left: 16, right: 16, alignItems: 'center', gap: 8 },
  pill: { borderRadius: 999, minHeight: 44, paddingHorizontal: 18, justifyContent: 'center', maxWidth: 480 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  text: { fontFamily: font.sansMedium, fontSize: 15, flexShrink: 1, paddingVertical: 11 },
  sep: { width: StyleSheet.hairlineWidth, alignSelf: 'stretch', marginVertical: 12, opacity: 0.6 },
  action: { minHeight: 44, justifyContent: 'center' },
  actionText: { fontFamily: font.sansSemi, fontSize: 15 },
  dot: { width: 6, height: 6, borderRadius: 3 },
  tall: { borderRadius: 22, paddingBottom: 12 },
  sug: { borderTopWidth: StyleSheet.hairlineWidth, paddingTop: 10, gap: 10 },
  sugText: { fontFamily: font.sans, fontSize: 14, lineHeight: 19 },
  chip: { minHeight: 34, borderRadius: 999, paddingHorizontal: 14, justifyContent: 'center' },
});
