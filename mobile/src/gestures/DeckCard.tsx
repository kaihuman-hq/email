// One Screener card (R2 3.7). Drag: translate + tilt, stamps "Let in" / "Block" fade in with the
// distance, one tick per side; release via decide(). The next card peeks 8 pt behind at 0.96 and
// lands with a light impact. A tap opens a read-only peek of the sender's mail subjects.
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from 'react';
import { Pressable, StyleSheet, Text, View, useColorScheme, type LayoutChangeEvent } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import type { Sender, Tile } from '../api/types';
import { haptics } from '../actions/haptics';
import { usePalette } from '../actions/palette';
import type { Palette } from '../theme/tokens';
import { font, radius } from '../theme/tokens';
import { LOCK_PX, armed, decide, progress, tickDue, tilt } from './swipe-core.ts';
import { fade, leave, settle, useReducedMotion } from './motion';

/** `fling` returns false when the card is already flying (the call is ignored). */
export interface DeckHandle { fling: (dir: 'right' | 'left', after: () => void) => boolean }

export interface DeckCardProps {
  sender: Sender;
  onAllow: () => void;
  onBlock: () => void;
  active: boolean;
  /** 0 = top, 1 = peeking behind. */
  depth: number;
  ref?: Ref<DeckHandle>;
}

export function DeckCard({ sender, onAllow, onBlock, active, depth, ref }: DeckCardProps) {
  const pal = usePalette();
  const dark = useColorScheme() === 'dark';
  const reduce = useReducedMotion();
  const [peek, setPeek] = useState(false);
  const x = useSharedValue(0);
  const y = useSharedValue(0);
  const op = useSharedValue(1);
  const width = useSharedValue(360);
  const height = useSharedValue(0);
  const scale = useSharedValue(depth === 0 ? 1 : 0.96);
  const lift = useSharedValue(depth === 0 ? 0 : 8);
  const last = useSharedValue<-1 | 0 | 1>(0);
  const flying = useSharedValue(false);
  const prevDepth = useRef(depth);

  const landed = useCallback(() => haptics.commit(), []);
  useEffect(() => {
    const was = prevDepth.current;
    prevDepth.current = depth;
    const s1 = depth === 0 ? 1 : 0.96;
    const l1 = depth === 0 ? 0 : 8;
    if (reduce) { scale.value = s1; lift.value = l1; if (was > 0 && depth === 0) landed(); return; }
    scale.value = withSpring(s1, settle);
    lift.value = withSpring(l1, settle, (done) => { 'worklet'; if (done && was > 0 && depth === 0) scheduleOnRN(landed); });
  }, [depth, reduce, scale, lift, landed]);

  const fling = useCallback((dir: 'right' | 'left', after: () => void): boolean => {
    if (flying.value) return false;
    flying.value = true;
    haptics.commit();
    const go = () => after();
    if (reduce) { op.value = withTiming(0, fade, (d) => { 'worklet'; if (d) scheduleOnRN(go); }); return true; }
    const to = (dir === 'right' ? 1 : -1) * width.value * 1.4;
    x.value = withSpring(to, leave, (d) => { 'worklet'; if (d) scheduleOnRN(go); });
    return true;
  }, [flying, op, reduce, width, x]);

  useImperativeHandle(ref, () => ({ fling }), [fling]);

  const release = useCallback((dx: number, dy: number, vx: number) => {
    const o = decide({ dx, dy, vx: vx / 1000, width: width.value, axis: 'x' });
    if (o === 'right') fling('right', onAllow);
    else if (o === 'left') fling('left', onBlock);
    else { x.value = withSpring(0, settle); y.value = withSpring(0, settle); }
  }, [fling, onAllow, onBlock, width, x, y]);

  const tick = useCallback(() => haptics.armed(), []);
  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    enabled: active && depth === 0,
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
  }), [active, depth, flying, last, release, tick, width, x, y]));

  const card = useAnimatedStyle(() => ({
    opacity: op.value,
    transform: [
      // + the height lost to the scale, so a peeking card's edge shows `lift` below the top card
      { translateX: x.value }, { translateY: y.value + lift.value + (height.value * (1 - scale.value)) / 2 },
      { rotate: `${tilt(x.value, width.value)}deg` }, { scale: scale.value },
    ],
  }));
  const allowStamp = useAnimatedStyle(() => ({ opacity: x.value > 0 ? progress(x.value, width.value) : 0 }));
  const blockStamp = useAnimatedStyle(() => ({ opacity: x.value < 0 ? progress(x.value, width.value) : 0 }));

  const onLayout = (e: LayoutChangeEvent) => { width.value = e.nativeEvent.layout.width; height.value = e.nativeEvent.layout.height; };
  const mails = `${sender.n} ${sender.n === 1 ? 'mail' : 'mails'}`;
  const subjects = peek ? sender.subjects : sender.subjects.slice(0, 3);

  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        onLayout={onLayout}
        pointerEvents={depth === 0 ? 'auto' : 'none'}
        importantForAccessibility={depth === 0 ? 'auto' : 'no-hide-descendants'}
        accessibilityElementsHidden={depth !== 0}
        style={[s.card, { backgroundColor: pal.card, borderColor: dark ? pal.line2 : pal.line }, card]}
      >
        <Pressable
          style={s.body}
          onPress={() => setPeek((p) => !p)}
          accessibilityRole="button"
          accessibilityLabel={`${sender.name || sender.addr}, ${mails}`}
          accessibilityHint={peek ? 'Shows fewer subjects' : 'Shows all subjects'}
          accessibilityActions={[{ name: 'allow', label: 'Let in' }, { name: 'block', label: 'Block' }]}
          onAccessibilityAction={(e) => void fling(e.nativeEvent.actionName === 'allow' ? 'right' : 'left', e.nativeEvent.actionName === 'allow' ? onAllow : onBlock)}
        >
          <SenderTile tile={sender.tile} size={72} pal={pal} dark={dark} />
          <Text style={[s.name, { color: pal.fg }]} numberOfLines={2}>{sender.name || sender.addr}</Text>
          <Text style={[s.addr, { color: pal.mut }]} numberOfLines={1}>{sender.addr}</Text>
          <Text style={[s.meta, { color: pal.fg2 }]}>{sender.category ? `${mails} · ${sender.category}` : mails}</Text>
          {sender.warn ? (
            <View style={[s.warn, { backgroundColor: pal.warnBg }]}>
              <Text style={[s.warnText, { color: pal.warn }]}>{sender.warn}</Text>
            </View>
          ) : null}
          <View style={[s.subjects, { borderTopColor: pal.line }]}>
            {subjects.map((t, i) => (
              <Text key={i} style={[s.subject, { color: pal.fg2, borderBottomColor: pal.line }]} numberOfLines={peek ? 3 : 1}>{t}</Text>
            ))}
            {!peek && sender.subjects.length > 3 ? <Text style={[s.more, { color: pal.mut }]}>+{sender.subjects.length - 3} more · tap to see</Text> : null}
          </View>
        </Pressable>
        <Animated.View style={[s.stamp, s.stampL, { borderColor: pal.acc }, allowStamp]} pointerEvents="none">
          <Text style={[s.stampText, { color: pal.acc }]}>Let in</Text>
        </Animated.View>
        <Animated.View style={[s.stamp, s.stampR, { borderColor: pal.bad }, blockStamp]} pointerEvents="none">
          <Text style={[s.stampText, { color: pal.bad }]}>Block</Text>
        </Animated.View>
      </Animated.View>
    </GestureDetector>
  );
}

/** Initials in a hued circle with the activity ring (no photos). */
export function SenderTile({ tile, size, pal, dark }: { tile: Tile; size: number; pal: Palette; dark: boolean }) {
  const bg = tile.hue === undefined ? pal.pane : `hsl(${tile.hue}, ${dark ? 28 : 46}%, ${dark ? 24 : 90}%)`;
  const ring = { hi: pal.ringHi, mid: pal.ringMid, lo: pal.ringLo, me: pal.acc }[tile.ring];
  return (
    <View style={{ width: size, height: size, borderRadius: size / 2, backgroundColor: bg, borderWidth: 1.5, borderColor: ring, alignItems: 'center', justifyContent: 'center' }}>
      <Text style={{ fontFamily: font.sansSemi, fontSize: size * 0.36, color: pal.fg }} accessible={false}>{tile.text}</Text>
    </View>
  );
}

const s = StyleSheet.create({
  card: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, borderRadius: radius.card, borderWidth: 1, overflow: 'hidden' },
  body: { flex: 1, padding: 24, alignItems: 'flex-start' },
  name: { fontFamily: font.serif, fontSize: 32, lineHeight: 38, marginTop: 20 },
  addr: { fontFamily: font.sans, fontSize: 15, marginTop: 4 },
  meta: { fontFamily: font.sansMedium, fontSize: 15, marginTop: 12 },
  warn: { borderRadius: 10, paddingHorizontal: 10, paddingVertical: 6, marginTop: 12 },
  warnText: { fontFamily: font.sansMedium, fontSize: 14 },
  subjects: { alignSelf: 'stretch', marginTop: 20, borderTopWidth: StyleSheet.hairlineWidth },
  subject: { fontFamily: font.sans, fontSize: 16, paddingVertical: 12, borderBottomWidth: StyleSheet.hairlineWidth },
  more: { fontFamily: font.sans, fontSize: 14, paddingTop: 10 },
  stamp: { position: 'absolute', top: 28, borderWidth: 2, borderRadius: 10, paddingHorizontal: 12, paddingVertical: 4 },
  stampL: { right: 24, transform: [{ rotate: '-8deg' }] },
  stampR: { right: 24, transform: [{ rotate: '8deg' }] },
  stampText: { fontFamily: font.sansSemi, fontSize: 20, letterSpacing: 0.5 },
});
