// One Sweep batch as a deck card (zero plan F1; look of the Screener's DeckCard): sender tile, the
// batch title in serif, why it is a batch, up to 3 subjects, and the suggested action at the foot.
// Swipe right = the suggestion, left = skip (keep for today); tap = the options sheet.
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, type Ref } from 'react';
import { Pressable, StyleSheet, Text, View, useColorScheme, type LayoutChangeEvent } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import type { SweepBatch } from '../api/types';
import { haptics } from '../actions/haptics';
import { usePalette } from '../actions/palette';
import { brand, font } from '../theme/tokens';
import { Avatar } from '../ui/Avatar';
import { rowTime } from '../time-core';
import { tzo, useNow } from '../ui/clock';
import { LOCK_PX, armed, decide, progress, tickDue, tilt } from '../gestures/swipe-core.ts';
import { depthPose } from '../gestures/deck-core.ts';
import { fade, leave, settle, useReducedMotion } from '../gestures/motion';
import { actionLabel, countLine, sourceLabel } from './sweep-core.ts';

export interface SweepHandle { fling: (dir: 'right' | 'left', after: () => void) => boolean }

export interface SweepCardProps {
  batch: SweepBatch;
  depth: number;
  rule: boolean;
  onAct: () => void;
  onSkip: () => void;
  onOpen: () => void;
  ref?: Ref<SweepHandle>;
}

const RADIUS = 26;
const HINT_REST = 0.32;

function shadow(dark: boolean, depth: number): string {
  if (depth > 0) return dark ? '0px 10px 24px -14px rgba(0,0,0,0.8)' : '0px 8px 20px -14px rgba(22,24,29,0.22)';
  return dark
    ? '0px 1px 0px rgba(255,255,255,0.03), 0px 26px 50px -22px rgba(0,0,0,0.9)'
    : '0px 1px 2px rgba(22,24,29,0.05), 0px 24px 44px -24px rgba(22,24,29,0.32)';
}

export function SweepCard({ batch, depth, rule, onAct, onSkip, onOpen, ref }: SweepCardProps) {
  const pal = usePalette();
  const dark = useColorScheme() === 'dark';
  const reduce = useReducedMotion();
  const now = useNow();
  const pose = depthPose(depth);
  const x = useSharedValue(0);
  const y = useSharedValue(0);
  const op = useSharedValue(1);
  const width = useSharedValue(360);
  const height = useSharedValue(0);
  const scale = useSharedValue(pose.scale);
  const lift = useSharedValue(pose.lift);
  const last = useSharedValue<-2 | -1 | 0 | 1>(0);
  const flying = useSharedValue(false);
  const prevDepth = useRef(depth);

  useEffect(() => {
    const was = prevDepth.current;
    prevDepth.current = depth;
    const p = depthPose(depth);
    if (reduce) { scale.value = p.scale; lift.value = p.lift; return; }
    scale.value = withSpring(p.scale, settle);
    lift.value = withSpring(p.lift, settle);
    if (was > 0 && depth === 0) haptics.commit();
  }, [depth, reduce, scale, lift]);

  const fling = useCallback((dir: 'right' | 'left', after: () => void): boolean => {
    if (flying.value) return false;
    flying.value = true;
    haptics.commit();
    const go = () => after();
    if (reduce) { op.value = withTiming(0, fade, (d) => { 'worklet'; if (d) scheduleOnRN(go); }); return true; }
    x.value = withSpring((dir === 'right' ? 1 : -1) * width.value * 1.4, leave, (d) => { 'worklet'; if (d) scheduleOnRN(go); });
    return true;
  }, [flying, op, reduce, width, x]);
  useImperativeHandle(ref, () => ({ fling }), [fling]);

  const release = useCallback((dx: number, dy: number, vx: number) => {
    const o = decide({ dx, dy, vx: vx / 1000, width: width.value, axis: 'x' });
    if (o === 'right') fling('right', onAct);
    else if (o === 'left') fling('left', onSkip);
    else { x.value = withSpring(0, settle); y.value = withSpring(0, settle); }
  }, [fling, onAct, onSkip, width, x, y]);

  const tick = useCallback(() => haptics.armed(), []);
  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    enabled: depth === 0,
    activeOffsetX: [-LOCK_PX, LOCK_PX],
    onActivate: () => { 'worklet'; last.value = 0; },
    onUpdate: (e) => {
      'worklet';
      if (flying.value) return;
      x.value = e.translationX;
      y.value = e.translationY * 0.25;
      const a = armed(e.translationX, width.value);
      if (tickDue(last.value, a)) scheduleOnRN(tick);
      last.value = a;
    },
    onDeactivate: (e) => { 'worklet'; if (!flying.value) scheduleOnRN(release, e.translationX, e.translationY, e.velocityX); },
  }), [depth, flying, last, release, tick, width, x, y]));

  const card = useAnimatedStyle(() => ({
    opacity: op.value,
    transform: [
      { translateX: x.value }, { translateY: y.value + lift.value + (height.value * (1 - scale.value)) / 2 },
      { rotate: `${tilt(x.value, width.value)}deg` }, { scale: scale.value },
    ],
  }));
  const actHint = useAnimatedStyle(() => {
    const p = x.value > 0 ? progress(x.value, width.value) : 0;
    const q = x.value < 0 ? progress(x.value, width.value) : 0;
    return { opacity: (HINT_REST + (1 - HINT_REST) * p) * (1 - q) };
  });
  const skipHint = useAnimatedStyle(() => {
    const p = x.value < 0 ? progress(x.value, width.value) : 0;
    const q = x.value > 0 ? progress(x.value, width.value) : 0;
    return { opacity: (HINT_REST + (1 - HINT_REST) * p) * (1 - q) };
  });
  const actWash = useAnimatedStyle(() => ({ opacity: x.value > 0 ? 0.12 * progress(x.value, width.value) : 0 }));

  const onLayout = (e: LayoutChangeEvent) => { width.value = e.nativeEvent.layout.width; height.value = e.nativeEvent.layout.height; };
  const label = actionLabel(batch.suggest);

  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        onLayout={onLayout}
        testID={depth === 0 ? 'sweep-card' : undefined}
        pointerEvents={depth === 0 ? 'auto' : 'none'}
        importantForAccessibility={depth === 0 ? 'auto' : 'no-hide-descendants'}
        accessibilityElementsHidden={depth !== 0}
        style={[s.card, { backgroundColor: pal.card, borderColor: dark ? pal.line2 : pal.edge, boxShadow: shadow(dark, depth) }, card]}
      >
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: brand.lime }, actWash]} pointerEvents="none" />
        <Pressable
          style={s.body}
          onPress={onOpen}
          accessibilityRole="button"
          accessibilityLabel={`${batch.title}, ${countLine(batch)}. ${batch.why}. Suggested: ${label}`}
          accessibilityHint="Shows the options"
          accessibilityActions={[{ name: 'act', label }, { name: 'skip', label: 'Skip' }]}
          onAccessibilityAction={(e) => void (e.nativeEvent.actionName === 'act' ? fling('right', onAct) : fling('left', onSkip))}
        >
          <View style={s.top}>
            <Avatar addr={batch.avatar?.addr ?? ''} name={batch.avatar?.name ?? batch.title} size={52} />
            <View style={[s.chip, { borderColor: dark ? pal.line2 : pal.line }]}>
              <Text style={[s.chipText, { color: pal.fg2 }]}>{sourceLabel(batch.source)}</Text>
            </View>
          </View>
          <Text style={[s.title, { color: pal.fg }]} numberOfLines={2}>{batch.title}</Text>
          <Text style={[s.meta, { color: pal.mut }]} numberOfLines={1}>{countLine(batch)}</Text>
          <Text style={[s.why, { color: pal.fg2 }]} numberOfLines={2}>{batch.why}</Text>

          <View style={[s.mail, { borderTopColor: pal.line }]}>
            {batch.sample.slice(0, 3).map((m) => (
              <View key={m.id} style={[s.sample, { borderBottomColor: pal.line }]}>
                <Text style={[s.subject, { color: pal.fg }]} numberOfLines={1}>{m.subject}</Text>
                <Text style={[s.time, { color: pal.mut }]}>{rowTime(m.at, now, tzo())}</Text>
              </View>
            ))}
            {batch.count > batch.sample.length ? (
              <Text style={[s.more, { color: pal.mut }]}>{`+${batch.count - Math.min(3, batch.sample.length)} more`}</Text>
            ) : null}
          </View>

          <View style={[s.suggest, { backgroundColor: pal.paper2 }]}>
            <Text style={[s.sLabel, { color: pal.mut }]}>Suggested</Text>
            <Text style={[s.sAction, { color: pal.fg }]} numberOfLines={1}>{label}</Text>
            {batch.rule ? (
              <Text style={[s.sRule, { color: rule ? pal.fg2 : pal.mut }]} numberOfLines={2}>
                {rule ? `+ rule: ${batch.rule.text}` : 'No rule this time'}
              </Text>
            ) : null}
          </View>

          <View style={s.hints} pointerEvents="none" accessible={false}>
            <Animated.View style={skipHint}><Text style={[s.hint, { color: pal.mut }]}>←  Skip</Text></Animated.View>
            <Animated.View style={actHint}><Text style={[s.hint, { color: pal.fg }]}>{`${label}  →`}</Text></Animated.View>
          </View>
        </Pressable>
      </Animated.View>
    </GestureDetector>
  );
}

const s = StyleSheet.create({
  card: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, borderRadius: RADIUS, borderWidth: StyleSheet.hairlineWidth * 2, overflow: 'hidden' },
  body: { flex: 1, paddingHorizontal: 22, paddingTop: 22, paddingBottom: 16 },
  top: { flexDirection: 'row', alignItems: 'flex-start', justifyContent: 'space-between' },
  chip: { borderRadius: 999, borderWidth: 1, paddingHorizontal: 11, paddingVertical: 5 },
  chipText: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.4 },
  title: { fontFamily: font.serif, fontSize: 30, lineHeight: 36, letterSpacing: -0.4, marginTop: 16 },
  meta: { fontFamily: font.sans, fontSize: 14, marginTop: 4 },
  why: { fontFamily: font.sans, fontSize: 15, lineHeight: 21, marginTop: 10 },
  mail: { flex: 1, marginTop: 16, paddingTop: 4, borderTopWidth: StyleSheet.hairlineWidth, overflow: 'hidden' },
  sample: { flexDirection: 'row', alignItems: 'baseline', gap: 10, paddingVertical: 10, borderBottomWidth: StyleSheet.hairlineWidth },
  subject: { flex: 1, fontFamily: font.serifMedium, fontSize: 17 },
  time: { fontFamily: font.sans, fontSize: 13, fontVariant: ['tabular-nums'] },
  more: { fontFamily: font.sans, fontSize: 13, marginTop: 10 },
  suggest: { borderRadius: 16, paddingHorizontal: 14, paddingVertical: 12, gap: 2 },
  sLabel: { fontFamily: font.sansMedium, fontSize: 11, letterSpacing: 0.6, textTransform: 'uppercase' },
  sAction: { fontFamily: font.sansSemi, fontSize: 17 },
  sRule: { fontFamily: font.sans, fontSize: 13, marginTop: 2 },
  hints: { flexDirection: 'row', justifyContent: 'space-between', paddingTop: 12 },
  hint: { fontFamily: font.sansMedium, fontSize: 13, letterSpacing: 0.3 },
});
