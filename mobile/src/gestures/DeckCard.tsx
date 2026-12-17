// One Screener card (R2 3.7). A sheet of paper with the sender's hue washed in at the top, the
// sender in serif and a preview of the newest mail (subject + first lines; the body comes from
// the thread doc, else the subjects carry it). Drag: translate + tilt, the card lifts a little,
// edge hints "← Block" / "Let in →" strengthen with the distance and a faint wash tints the paper;
// one tick per side; release via decide(). Cards behind sit lower and smaller (deck-core
// depthPose) and land with a light impact. A tap lists every subject of the sender (peek).
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from 'react';
import { Pressable, StyleSheet, Text, View, useColorScheme, type LayoutChangeEvent } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import { useQuery } from '@tanstack/react-query';
import type { Sender, Tile } from '../api/types';
import { useApi } from '../api/client';
import { haptics } from '../actions/haptics';
import { usePalette } from '../actions/palette';
import type { Palette } from '../theme/tokens';
import { font } from '../theme/tokens';
import { LOCK_PX, armed, decide, progress, tickDue, tilt } from './swipe-core.ts';
import { allowHint as allowWord, depthPose, hueOf, preview, tint, washStep } from './deck-core.ts';
import { fade, leave, settle, useReducedMotion } from './motion';

/** `fling` returns false when the card is already flying (the call is ignored). */
export interface DeckHandle { fling: (dir: 'right' | 'left', after: () => void) => boolean }

export interface DeckCardProps {
  sender: Sender;
  onAllow: () => void;
  onBlock: () => void;
  active: boolean;
  /** 0 = top, 1.. = behind. */
  depth: number;
  ref?: Ref<DeckHandle>;
}

const RADIUS = 26;
const WASH_H = 200;
const WASH_STEPS = 24;
/** Resting opacity of the edge hints (they reach 1 at the commit point). */
const HINT_REST = 0.32;

function shadow(dark: boolean, depth: number): string {
  if (depth > 0) return dark ? '0px 10px 24px -14px rgba(0,0,0,0.8)' : '0px 8px 20px -14px rgba(22,24,29,0.22)';
  return dark
    ? '0px 1px 0px rgba(255,255,255,0.03), 0px 26px 50px -22px rgba(0,0,0,0.9)'
    : '0px 1px 2px rgba(22,24,29,0.05), 0px 24px 44px -24px rgba(22,24,29,0.32)';
}

export function DeckCard({ sender, onAllow, onBlock, active, depth, ref }: DeckCardProps) {
  const pal = usePalette();
  const api = useApi();
  const dark = useColorScheme() === 'dark';
  const reduce = useReducedMotion();
  const [peek, setPeek] = useState(false);
  const pose = depthPose(depth);
  const x = useSharedValue(0);
  const y = useSharedValue(0);
  const op = useSharedValue(1);
  const width = useSharedValue(360);
  const height = useSharedValue(0);
  const scale = useSharedValue(pose.scale);
  const lift = useSharedValue(pose.lift);
  const held = useSharedValue(0);
  const last = useSharedValue<-2 | -1 | 0 | 1>(0);
  const flying = useSharedValue(false);
  const prevDepth = useRef(depth);

  // The newest mail's text for the preview (top two cards only; the thread GET never marks read).
  const first = sender.thread_ids[0];
  const doc = useQuery({
    queryKey: ['thread', first],
    queryFn: () => api.thread(first!),
    enabled: !!first && depth <= 1,
    retry: false,
  });
  const newest = doc.data?.messages[doc.data.messages.length - 1];
  const body = newest ? preview(newest.text, 320) : '';

  const landed = useCallback(() => haptics.commit(), []);
  useEffect(() => {
    const was = prevDepth.current;
    prevDepth.current = depth;
    const p = depthPose(depth);
    if (reduce) { scale.value = p.scale; lift.value = p.lift; if (was > 0 && depth === 0) landed(); return; }
    scale.value = withSpring(p.scale, settle);
    lift.value = withSpring(p.lift, settle, (done) => { 'worklet'; if (done && was > 0 && depth === 0) scheduleOnRN(landed); });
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
    held.value = reduce ? 0 : withSpring(0, settle);
    const o = decide({ dx, dy, vx: vx / 1000, width: width.value, axis: 'x' });
    if (o === 'right') fling('right', onAllow);
    else if (o === 'left') fling('left', onBlock);
    else { x.value = withSpring(0, settle); y.value = withSpring(0, settle); }
  }, [fling, held, onAllow, onBlock, reduce, width, x, y]);

  const tick = useCallback(() => haptics.armed(), []);
  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    enabled: active && depth === 0,
    activeOffsetX: [-LOCK_PX, LOCK_PX],
    onActivate: () => { 'worklet'; last.value = 0; if (!reduce) held.value = withSpring(1, settle); },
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
  }), [active, depth, flying, held, last, reduce, release, tick, width, x, y]));

  const card = useAnimatedStyle(() => ({
    opacity: op.value,
    transform: [
      // + the height lost to the scale, so a card behind shows `lift` below the top card's edge
      { translateX: x.value }, { translateY: y.value + lift.value + (height.value * (1 - scale.value)) / 2 },
      { rotate: `${tilt(x.value, width.value)}deg` }, { scale: scale.value * (1 + 0.015 * held.value) },
    ],
  }));
  const allowHint = useAnimatedStyle(() => {
    const p = x.value > 0 ? progress(x.value, width.value) : 0;
    const q = x.value < 0 ? progress(x.value, width.value) : 0;
    return { opacity: (HINT_REST + (1 - HINT_REST) * p) * (1 - q), transform: [{ translateX: 6 * p }] };
  });
  const blockHint = useAnimatedStyle(() => {
    const p = x.value < 0 ? progress(x.value, width.value) : 0;
    const q = x.value > 0 ? progress(x.value, width.value) : 0;
    return { opacity: (HINT_REST + (1 - HINT_REST) * p) * (1 - q), transform: [{ translateX: -6 * p }] };
  });
  const allowWash = useAnimatedStyle(() => ({ opacity: x.value > 0 ? 0.09 * progress(x.value, width.value) : 0 }));
  const blockWash = useAnimatedStyle(() => ({ opacity: x.value < 0 ? 0.09 * progress(x.value, width.value) : 0 }));

  const onLayout = (e: LayoutChangeEvent) => { width.value = e.nativeEvent.layout.width; height.value = e.nativeEvent.layout.height; };
  const mails = `${sender.n} ${sender.n === 1 ? 'mail' : 'mails'}`;
  const hue = sender.tile.hue ?? hueOf(sender.addr);
  const tone = tint(hue, dark);
  const subject = sender.subjects[0] ?? '';
  const others = sender.subjects.slice(1);

  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        onLayout={onLayout}
        pointerEvents={depth === 0 ? 'auto' : 'none'}
        importantForAccessibility={depth === 0 ? 'auto' : 'no-hide-descendants'}
        accessibilityElementsHidden={depth !== 0}
        style={[s.card, { backgroundColor: pal.card, borderColor: dark ? pal.line2 : pal.edge, boxShadow: shadow(dark, depth) }, card]}
      >
        <View style={s.wash} pointerEvents="none">
          {Array.from({ length: WASH_STEPS }, (_, i) => (
            <View key={i} style={{ flex: 1, backgroundColor: tone.wash, opacity: washStep(i, WASH_STEPS) }} />
          ))}
        </View>
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: pal.acc }, allowWash]} pointerEvents="none" />
        <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: pal.bad }, blockWash]} pointerEvents="none" />
        <Pressable
          style={s.body}
          onPress={() => setPeek((p) => !p)}
          accessibilityRole="button"
          accessibilityLabel={`${sender.name || sender.addr}, ${mails}`}
          accessibilityHint={peek ? 'Shows the newest mail' : 'Shows all subjects'}
          accessibilityActions={[{ name: 'allow', label: 'Let in' }, { name: 'block', label: 'Block' }]}
          onAccessibilityAction={(e) => void fling(e.nativeEvent.actionName === 'allow' ? 'right' : 'left', e.nativeEvent.actionName === 'allow' ? onAllow : onBlock)}
        >
          <View style={s.top}>
            <SenderTile tile={{ ...sender.tile, hue }} size={64} pal={pal} dark={dark} />
            {sender.suggest ? (
              <View testID="deck-suggest" style={[s.cat, { borderColor: dark ? pal.line2 : pal.line, backgroundColor: pal.paper2 }]}>
                <Text style={[s.catText, { color: pal.fg }]}>{`Suggested: ${allowWord(sender.suggest).replace('  →', '')}`}</Text>
              </View>
            ) : sender.category ? (
              <View style={[s.cat, { borderColor: dark ? pal.line2 : pal.line, backgroundColor: pal.card }]}>
                <Text style={[s.catText, { color: tone.ink }]}>{sender.category}</Text>
              </View>
            ) : null}
          </View>
          <Text style={[s.name, { color: pal.fg }]} numberOfLines={2}>{sender.name || sender.addr}</Text>
          <Text style={[s.addr, { color: pal.mut }]} numberOfLines={1}>{`${sender.addr}  ·  ${mails}`}</Text>
          {sender.warn ? (
            <View style={[s.warn, { backgroundColor: pal.warnBg }]}>
              <Text style={[s.warnText, { color: pal.warn }]}>{sender.warn}</Text>
            </View>
          ) : null}

          <View style={[s.mail, { borderTopColor: pal.line }]}>
            {peek ? (
              sender.subjects.map((t, i) => (
                <Text key={i} style={[s.peekRow, { color: pal.fg2, borderBottomColor: pal.line }]} numberOfLines={3}>{t}</Text>
              ))
            ) : (
              <>
                <Text style={[s.subject, { color: pal.fg }]} numberOfLines={2}>{subject}</Text>
                {body ? (
                  <Text style={[s.preview, { color: pal.fg2 }]} numberOfLines={7}>{body}</Text>
                ) : null}
                {others.length ? (
                  <Text style={[s.more, { color: pal.mut }]} numberOfLines={1}>
                    {others.length === 1 ? `Also: ${others[0]}` : `Also: ${others[0]} · +${others.length - 1} more`}
                  </Text>
                ) : null}
              </>
            )}
          </View>

          <View style={s.hints} pointerEvents="none" accessible={false}>
            <Animated.View style={blockHint}><Text style={[s.hint, { color: pal.bad }]}>←  Block</Text></Animated.View>
            <Animated.View style={allowHint}><Text style={[s.hint, { color: pal.accText }]}>{allowWord(sender.suggest)}</Text></Animated.View>
          </View>
        </Pressable>
      </Animated.View>
    </GestureDetector>
  );
}

/** Initials in a hued circle with the activity ring (no photos). */
export function SenderTile({ tile, size, pal, dark }: { tile: Tile; size: number; pal: Palette; dark: boolean }) {
  const bg = tile.hue === undefined ? pal.pane : `hsl(${tile.hue}, ${dark ? 26 : 44}%, ${dark ? 30 : 84}%)`;
  const ink = tile.hue === undefined ? pal.fg : `hsl(${tile.hue}, ${dark ? 40 : 34}%, ${dark ? 86 : 26}%)`;
  const ring = { hi: pal.ringHi, mid: pal.ringMid, lo: pal.ringLo, me: pal.acc }[tile.ring];
  return (
    <View style={{ width: size, height: size, borderRadius: size / 2, borderWidth: 1.5, borderColor: ring, padding: 3, backgroundColor: pal.card }}>
      <View style={{ flex: 1, borderRadius: size, backgroundColor: bg, alignItems: 'center', justifyContent: 'center' }}>
        <Text style={{ fontFamily: font.sansSemi, fontSize: size * 0.32, color: ink, letterSpacing: 0.3 }} accessible={false}>{tile.text}</Text>
      </View>
    </View>
  );
}

const s = StyleSheet.create({
  card: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, borderRadius: RADIUS, borderWidth: StyleSheet.hairlineWidth * 2, overflow: 'hidden' },
  wash: { position: 'absolute', top: 0, left: 0, right: 0, height: WASH_H },
  body: { flex: 1, paddingHorizontal: 24, paddingTop: 24, paddingBottom: 18 },
  top: { flexDirection: 'row', alignItems: 'flex-start', justifyContent: 'space-between' },
  cat: { borderRadius: 999, borderWidth: 1, paddingHorizontal: 11, paddingVertical: 5 },
  catText: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.4 },
  name: { fontFamily: font.serif, fontSize: 32, lineHeight: 38, letterSpacing: -0.4, marginTop: 18 },
  addr: { fontFamily: font.sans, fontSize: 14, marginTop: 4 },
  warn: { alignSelf: 'flex-start', borderRadius: 10, paddingHorizontal: 10, paddingVertical: 6, marginTop: 12 },
  warnText: { fontFamily: font.sansMedium, fontSize: 14 },
  mail: { flex: 1, marginTop: 20, paddingTop: 18, borderTopWidth: StyleSheet.hairlineWidth, overflow: 'hidden' },
  subject: { fontFamily: font.serifMedium, fontSize: 21, lineHeight: 27 },
  preview: { fontFamily: font.sans, fontSize: 15, lineHeight: 23, marginTop: 10 },
  more: { fontFamily: font.sans, fontSize: 13, marginTop: 14 },
  peekRow: { fontFamily: font.sans, fontSize: 16, paddingVertical: 11, borderBottomWidth: StyleSheet.hairlineWidth },
  hints: { flexDirection: 'row', justifyContent: 'space-between', paddingTop: 12 },
  hint: { fontFamily: font.sansMedium, fontSize: 13, letterSpacing: 0.3 },
});
